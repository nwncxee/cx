//! Pure-Rust NUI inline color-token hooks (`managed/Services/Nui/NuiColorHooks.cs`).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::nui::color_text::{ColorPiece, ColorTextState, MAX_PIECES, plan, plan_at, width};

use crate::engine::abi::NkRect;
use crate::engine::engine_gen::fns::{
    NkClearFn, NkDrawListAddTextFn, NkEditBufferFn, NkFontTextWidthFn, NuiTextWidgetDrawFn,
    encoding_single_char_to_utf8,
};
use crate::engine::engine_gen::views::{NkContext, NkUserFont};
use crate::engine::engine_gen::SymId;
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, store_opt_fn};
use crate::platform::sync::{LazyGlobal, SpinMutex};

pub type NoticeCb = unsafe extern "C" fn(msg: *const u8, len: usize);

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_TOKENS: KnobRef = KnobRef::new(b"nui.colortokens");

static WIDTH_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static WIDTH_TARGET: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ADD_TEXT_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static EDIT_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static BLOCK_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CLEAR_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CTX_SLOT: AtomicPtr<isize> = AtomicPtr::new(core::ptr::null_mut());
static NOTICE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LIVE: AtomicBool = AtomicBool::new(false);

static STATE: LazyGlobal<SpinMutex<ColorTextState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<ColorTextState> {
    STATE.get_or_init(|| SpinMutex::new(ColorTextState::new()))
}

#[inline]
fn on() -> bool {
    K_ENABLED.bool_or(true) && K_TOKENS.bool_or(true)
}

#[inline]
fn codepoint_of(b: u8) -> i32 {
    match encoding_single_char_to_utf8() {
        Some(f) => unsafe { f(b, 0) },
        None => b as i32,
    }
}

fn emit_fail(ctx: &mut HostContext<'_>, why: &str) {
    ctx.log.always(&format!(
        "NuiColorText: {why} -- NUI text shows colour tokens as the stock client does"
    ));
    if let Some(cb) = unsafe { read_trampoline::<NoticeCb>(&NOTICE_CB) } {
        let msg = format!("Colour tokens in NUI text are off: {why}");
        unsafe { cb(msg.as_ptr(), msg.len()) };
    }
}

/// Install the 5 Nuklear text hooks and capture `g_pNuklear`.
pub fn init(ctx: &mut HostContext<'_>, notice_cb: Option<NoticeCb>) -> bool {
    store_opt_fn(&NOTICE_CB, notice_cb);
    let _ = state_lock();
    let syms = [
        SymId::NkFontTextWidth,
        SymId::NkDrawListAddText,
        SymId::NkEditBuffer,
        SymId::NuiTextWidgetDraw,
        SymId::NkClear,
        SymId::Nuklear,
    ];
    if !crate::services::require_syms(ctx, &syms, "NuiColorText")
        || !crate::services::require_classes(ctx, &["NkContext", "NkUserFont"], "NuiColorText")
    {
        emit_fail(ctx, "a nuklear text function or field did not resolve");
        return false;
    }
    let nuklear_slot = ctx.symbols.resolve(ctx.builds, SymId::Nuklear);
    let width_target = ctx.symbols.resolve(ctx.builds, SymId::NkFontTextWidth);
    CTX_SLOT.store(
        core::ptr::with_exposed_provenance_mut(nuklear_slot as usize),
        Ordering::Release,
    );
    WIDTH_TARGET.store(
        core::ptr::with_exposed_provenance_mut(width_target as usize),
        Ordering::Release,
    );
    let w_orig = ctx
        .hooks
        .install_sym(SymId::NkFontTextWidth, on_width as *const () as usize as isize);
    let e_orig = ctx
        .hooks
        .install_sym(SymId::NkEditBuffer, on_edit as *const () as usize as isize);
    let b_orig = ctx
        .hooks
        .install_sym(SymId::NuiTextWidgetDraw, on_block as *const () as usize as isize);
    let c_orig = ctx
        .hooks
        .install_sym(SymId::NkClear, on_clear as *const () as usize as isize);
    let a_orig = ctx
        .hooks
        .install_sym(SymId::NkDrawListAddText, on_add_text as *const () as usize as isize);
    let w_ok = crate::services::store_trampoline(&WIDTH_ORIG, w_orig);
    let e_ok = crate::services::store_trampoline(&EDIT_ORIG, e_orig);
    let b_ok = crate::services::store_trampoline(&BLOCK_ORIG, b_orig);
    let c_ok = crate::services::store_trampoline(&CLEAR_ORIG, c_orig);
    let a_ok = crate::services::store_trampoline(&ADD_TEXT_ORIG, a_orig);
    let ok = w_ok && e_ok && b_ok && c_ok && a_ok;
    LIVE.store(ok, Ordering::Release);
    if ok {
        super::text_wrap::init(ctx);
    } else {
        emit_fail(ctx, "a nuklear text function did not hook");
    }
    ok
}

#[inline]
unsafe fn read_ctx_alloc() -> u64 {
    let slot = CTX_SLOT.load(Ordering::Acquire);
    if slot.is_null() {
        return 0;
    }
    let ctx = unsafe { *slot };
    if ctx == 0 {
        0
    } else {
        unsafe { NkContext::new(ctx).mem_allocated() }
    }
}

unsafe extern "C" fn on_width(user_data: isize, height: f32, text: *mut u8, len: i32) -> f32 {
    let Some(orig) = (unsafe { read_trampoline::<NkFontTextWidthFn>(&WIDTH_ORIG) }) else {
        return 0.0;
    };
    if !LIVE.load(Ordering::Acquire) || text.is_null() || len <= 0 {
        return unsafe { orig(user_data, height, text, len) };
    }
    let bytes = unsafe { core::slice::from_raw_parts(text, len as usize) };
    let enabled = on();
    let mut st = state_lock().lock();
    width(
        &mut st,
        enabled,
        bytes,
        |run| unsafe { orig(user_data, height, run.as_ptr().cast_mut(), run.len() as i32) },
        codepoint_of,
    )
}

/// What measures a font whose `nk_user_font.width` is `width`, with colour tokens as letters: the game's own function, not
/// the hook on it.
///
/// # Safety
/// `width` is zero or a live width function.
pub(super) unsafe fn raw_width(width: isize) -> Option<NkFontTextWidthFn> {
    if core::ptr::with_exposed_provenance::<c_void>(width as usize) == WIDTH_TARGET.load(Ordering::Acquire).cast_const() {
        unsafe { read_trampoline::<NkFontTextWidthFn>(&WIDTH_ORIG) }
    } else if width > 0 {
        Some(unsafe {
            core::mem::transmute::<*const (), NkFontTextWidthFn>(
                core::ptr::with_exposed_provenance::<()>(width as usize),
            )
        })
    } else {
        None
    }
}

unsafe extern "C" fn on_add_text(
    list: isize,
    font: isize,
    r: NkRect,
    text: *mut u8,
    len: i32,
    height: f32,
    fg: u32,
) {
    let Some(orig) = (unsafe { read_trampoline::<NkDrawListAddTextFn>(&ADD_TEXT_ORIG) }) else {
        return;
    };
    if !LIVE.load(Ordering::Acquire) || text.is_null() || len <= 0 {
        unsafe { orig(list, font, r, text, len, height, fg) };
        return;
    }
    let bytes = unsafe { core::slice::from_raw_parts(text, len as usize) };
    let f = NkUserFont::new(font);
    let f_ud = unsafe { f.user_data() };
    let f_h = unsafe { f.height() };
    let width_fn = unsafe { raw_width(f.width()) };

    let ctx_slot = CTX_SLOT.load(Ordering::Acquire);
    let mem_ptr = if ctx_slot.is_null() {
        0
    } else {
        let ctx = unsafe { *ctx_slot };
        if ctx == 0 {
            0
        } else {
            unsafe { NkContext::new(ctx).mem_ptr() }
        }
    };
    let at = (text as isize).wrapping_sub(mem_ptr) as u64;

    let mut pieces = [ColorPiece::default(); MAX_PIECES];
    let n = match width_fn {
        Some(wf) => {
            let enabled = on();
            let mut st = state_lock().lock();
            plan_at(
                &mut st,
                enabled,
                at,
                bytes,
                fg,
                |run| unsafe { wf(f_ud, f_h, run.as_ptr().cast_mut(), run.len() as i32) },
                codepoint_of,
                &mut pieces,
            )
        }
        None => -1,
    };
    if n < 0 {
        unsafe { orig(list, font, r, text, len, height, fg) };
        return;
    }
    let count = (n as usize).min(MAX_PIECES);
    for p in &pieces[..count] {
        let at_rect = NkRect {
            x: r.x + p.x,
            y: r.y,
            w: r.w - p.x,
            h: r.h,
        };
        let ptr = unsafe { text.add(p.start as usize) };
        unsafe { orig(list, font, at_rect, ptr, p.length, height, p.color) };
    }
}

unsafe extern "C" fn on_edit(ctx: isize, flags: u32, edit: isize, filter: isize) -> u32 {
    let Some(orig) = (unsafe { read_trampoline::<NkEditBufferFn>(&EDIT_ORIG) }) else {
        return 0;
    };
    let c = NkContext::new(ctx);
    let wrap = unsafe { super::text_wrap::begin(ctx, flags, edit) };
    let flags = wrap.as_ref().map_or(flags, |w| w.flags);
    let from = unsafe { c.mem_allocated() };
    state_lock().lock().enter_edit();
    let r = unsafe { orig(ctx, flags, edit, filter) };
    if let Some(w) = &wrap {
        unsafe { super::text_wrap::end(ctx, w) };
    }
    let to = unsafe { c.mem_allocated() };
    let mut st = state_lock().lock();
    st.leave_edit();
    st.mark(from, to, true);
    drop(st);
    unsafe { super::overlay::on_edit(edit) };
    super::window_keys::note_edit(flags, r);
    r
}

unsafe extern "C" fn on_block(arg0: isize, arg1: isize, arg2: isize) {
    let Some(orig) = (unsafe { read_trampoline::<NuiTextWidgetDrawFn>(&BLOCK_ORIG) }) else {
        return;
    };
    let from = unsafe { read_ctx_alloc() };
    unsafe { orig(arg0, arg1, arg2) };
    let to = unsafe { read_ctx_alloc() };
    state_lock().lock().mark(from, to, false);
}

unsafe extern "C" fn on_clear(ctx: isize) {
    if let Some(orig) = unsafe { read_trampoline::<NkClearFn>(&CLEAR_ORIG) } {
        unsafe { orig(ctx) };
    }
    state_lock().lock().end_frame();
}

// ---------------------------------------------------------------------------
// Direct APIs exposed to SelfChecks / NuiColorText C# facade
// ---------------------------------------------------------------------------

pub fn begin_block() {
    state_lock().lock().begin_block();
}

pub fn end_block() {
    state_lock().lock().end_block();
}

pub fn enter_edit() {
    state_lock().lock().enter_edit();
}

pub fn leave_edit() {
    state_lock().lock().leave_edit();
}

pub fn mark(from: u64, to: u64, edit: bool) {
    state_lock().lock().mark(from, to, edit);
}

pub fn end_frame() {
    state_lock().lock().end_frame();
}

/// Pure `Plan` entry point for SelfChecks / FFI callers.
///
/// # Safety
/// `width_cb` must be safe to call with `user_data`, `height`, pointer, and length.
pub unsafe fn plan_direct(
    utf8: &[u8],
    fg: u32,
    user_data: isize,
    height: f32,
    width_cb: Option<NkFontTextWidthFn>,
    into: &mut [ColorPiece],
) -> i32 {
    let Some(wf) = width_cb else {
        return -1;
    };
    let enabled = on();
    let mut st = state_lock().lock();
    plan(
        &mut st,
        enabled,
        utf8,
        fg,
        |run| unsafe { wf(user_data, height, run.as_ptr().cast_mut(), run.len() as i32) },
        codepoint_of,
        into,
    )
}

/// Pure `PlanAt` entry point for SelfChecks / FFI callers.
///
/// # Safety
/// `width_cb` must be safe to call with `user_data`, `height`, pointer, and length.
pub unsafe fn plan_at_direct(
    at: u64,
    utf8: &[u8],
    fg: u32,
    user_data: isize,
    height: f32,
    width_cb: Option<NkFontTextWidthFn>,
    into: &mut [ColorPiece],
) -> i32 {
    let Some(wf) = width_cb else {
        return -1;
    };
    let enabled = on();
    let mut st = state_lock().lock();
    plan_at(
        &mut st,
        enabled,
        at,
        utf8,
        fg,
        |run| unsafe { wf(user_data, height, run.as_ptr().cast_mut(), run.len() as i32) },
        codepoint_of,
        into,
    )
}

/// Pure `Width` entry point for SelfChecks / FFI callers.
///
/// # Safety
/// `width_cb` must be safe to call with `user_data`, `height`, pointer, and length.
pub unsafe fn width_direct(
    utf8: &[u8],
    user_data: isize,
    height: f32,
    width_cb: Option<NkFontTextWidthFn>,
) -> f32 {
    let Some(wf) = width_cb else {
        return 0.0;
    };
    let enabled = on();
    let mut st = state_lock().lock();
    width(
        &mut st,
        enabled,
        utf8,
        |run| unsafe { wf(user_data, height, run.as_ptr().cast_mut(), run.len() as i32) },
        codepoint_of,
    )
}
