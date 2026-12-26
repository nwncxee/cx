//! Pure-Rust hot NUI leaf widget off-screen cull and panel layout helpers
//! (`managed/Services/Nui/NuiService.cs`, `managed/Services/Nui/NuiNuklear.cs`).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicPtr, Ordering};

use cx_core::nui::hit::{CULL_MARGIN, box_offscreen};

use crate::engine::builds;
use crate::engine::engine_gen::fns::NuiWidgetRenderFn;
use crate::engine::engine_gen::views::{NkContext, NkPanel, NkWindow, Nui__Layout__Layoutable};
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, store_opt_fn};

pub type NoticeCb = unsafe extern "C" fn(msg: *const u8, len: usize);

/// `NK_LAYOUT_STATIC_FREE` (`NuiNuklear.StaticFree`).
const STATIC_FREE: i32 = 6;

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_CULL: KnobRef = KnobRef::new(b"nui.cull");

static RENDER_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NOTICE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static STATEFUL_VPTR: AtomicIsize = AtomicIsize::new(0);

static SEEN: AtomicI64 = AtomicI64::new(0);
static SKIPPED: AtomicI64 = AtomicI64::new(0);
static DRAWN: AtomicI64 = AtomicI64::new(0);
static COUNTING: AtomicBool = AtomicBool::new(false);

/// A widget's rectangle and panel clip in Nuklear layout space.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WidgetBox {
    pub panel: isize,
    pub left: f32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub clip_x: f32,
    pub clip_y: f32,
    pub clip_w: f32,
    pub clip_h: f32,
}

/// Panel fields modified by `start_row`, saved to restore via `end_row`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RowSave {
    pub moved: u8,
    pub index: i32,
    pub at_y: f32,
    pub item_offset: f32,
}

fn emit_fail(ctx: Option<&mut HostContext<'_>>, why: &str) {
    let line = format!("NuiService: {why} -- the off-screen cull stands down");
    if let Some(c) = ctx {
        c.log.always(&line);
    } else {
        crate::runtime::log::global_always(&line);
    }
    if let Some(cb) = unsafe { read_trampoline::<NoticeCb>(&NOTICE_CB) } {
        let msg = format!("NUI off-screen skip is off: {why}");
        unsafe { cb(msg.as_ptr(), msg.len()) };
    }
}

/// Install the `Widget::Render` hook after verifying `Nui::Layout::Layoutable` and `StatefulWidget` vtable slot.
pub fn init(ctx: &mut HostContext<'_>, notice_cb: Option<NoticeCb>) -> bool {
    store_opt_fn(&NOTICE_CB, notice_cb);
    if !crate::services::require_classes(ctx, &["Nui::Layout::Layoutable"], "NuiService") {
        return false;
    }
    let render = ctx.symbols.resolve(ctx.builds, SymId::NuiWidgetRender);
    let stateful_sym = ctx.symbols.resolve(ctx.builds, SymId::NuiStatefulWidgetVtbl);
    let stateful_vptr = crate::engine::abi::vtbl(stateful_sym);
    if render <= 0 || stateful_vptr == 0 {
        emit_fail(
            Some(ctx),
            "Widget::Render or the StatefulWidget vtable did not resolve",
        );
        return false;
    }
    let render_slot_off = builds::offset(LayoutId::NuiRenderSlot);
    if render_slot_off < 0 {
        emit_fail(Some(ctx), "StatefulWidget Render slot offset unresolved");
        return false;
    }
    let slot_entry = unsafe {
        core::ptr::read_unaligned(
            core::ptr::with_exposed_provenance::<isize>((stateful_vptr + render_slot_off) as usize),
        )
    };
    if slot_entry != render {
        emit_fail(
            Some(ctx),
            "the StatefulWidget vtable's Render slot is not Widget::Render",
        );
        return false;
    }
    STATEFUL_VPTR.store(stateful_vptr, Ordering::Release);
    let orig = ctx.hooks.install_sym(
        SymId::NuiWidgetRender,
        on_widget_render as *const () as usize as isize,
    );
    if orig <= 0 {
        emit_fail(Some(ctx), "Widget::Render did not hook");
        return false;
    }
    RENDER_ORIG.store(
        core::ptr::with_exposed_provenance_mut(orig as usize),
        Ordering::Release,
    );
    COUNTING.store(true, Ordering::Release);
    true
}

/// Temporarily advance panel row fields when the current row is full.
///
/// # Safety
/// `panel` must point to a valid `nk_panel`.
pub unsafe fn start_row(panel: isize) -> RowSave {
    let p = NkPanel::new(panel);
    let index = unsafe { p.row_index() };
    let at_y = unsafe { p.at_y() };
    let item_offset = unsafe { p.row_item_offset() };
    if unsafe { p.row_columns() } > index {
        return RowSave {
            moved: 0,
            index,
            at_y,
            item_offset,
        };
    }
    unsafe {
        p.set_row_index(0);
        p.set_at_y(at_y + p.row_height());
        p.set_row_item_offset(0.0);
    }
    RowSave {
        moved: 1,
        index,
        at_y,
        item_offset,
    }
}

/// Restore panel row fields modified by `start_row`.
///
/// # Safety
/// `panel` must point to a valid `nk_panel`.
pub unsafe fn end_row(panel: isize, save: &RowSave) {
    if save.moved == 0 {
        return;
    }
    let p = NkPanel::new(panel);
    unsafe {
        p.set_row_index(save.index);
        p.set_at_y(save.at_y);
        p.set_row_item_offset(save.item_offset);
    }
}

/// Populate `b.clip_*` from `panel->clip`.
///
/// # Safety
/// `panel` must point to a valid `nk_panel`.
#[inline]
pub unsafe fn read_clip(panel: isize, b: &mut WidgetBox) {
    let clip = NkPanel::new(panel).clip_ptr();
    unsafe {
        b.clip_x = *clip;
        b.clip_y = *clip.add(1);
        b.clip_w = *clip.add(2);
        b.clip_h = *clip.add(3);
    }
}

/// Read the pre-pushed layout rect for `self_ptr` inside `ctx`, if the panel is in a `STATIC_FREE` row.
///
/// # Safety
/// `self_ptr` and `ctx` must point to valid `Nui::Layout::Layoutable` and `nk_context` structs.
pub unsafe fn try_box(self_ptr: isize, ctx: isize) -> Option<WidgetBox> {
    if self_ptr == 0 || ctx == 0 {
        return None;
    }
    if unsafe { Nui__Layout__Layoutable::new(self_ptr).no_push() } != 0 {
        return None;
    }
    let win = unsafe { NkContext::new(ctx).current() };
    if win == 0 {
        return None;
    }
    let p = unsafe { NkWindow::new(win).layout() };
    if p == 0 {
        return None;
    }
    let panel = NkPanel::new(p);
    if unsafe { panel.row_type() } != STATIC_FREE {
        return None;
    }
    let item = panel.row_item_ptr();
    let ox_ptr = unsafe { panel.offset_x() };
    let oy_ptr = unsafe { panel.offset_y() };
    let ox = if ox_ptr != 0 {
        (unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u32>(ox_ptr as usize)) })
            as f32
    } else {
        0.0
    };
    let oy = if oy_ptr != 0 {
        (unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u32>(oy_ptr as usize)) })
            as f32
    } else {
        0.0
    };
    let item0 = unsafe { *item };
    let item1 = unsafe { *item.add(1) };
    let item2 = unsafe { *item.add(2) };
    let item3 = unsafe { *item.add(3) };
    let left = unsafe { panel.at_x() } + item0;
    let mut b = WidgetBox {
        panel: p,
        left,
        x: left - ox,
        y: unsafe { panel.at_y() } + item1 - oy,
        w: item2,
        h: item3,
        clip_x: 0.0,
        clip_y: 0.0,
        clip_w: 0.0,
        clip_h: 0.0,
    };
    unsafe { read_clip(p, &mut b) };
    Some(b)
}

#[inline]
unsafe fn offscreen(self_ptr: isize, b: &WidgetBox) -> bool {
    let vptr = unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(self_ptr as usize)) };
    if vptr == STATEFUL_VPTR.load(Ordering::Relaxed) {
        return false;
    }
    if !box_offscreen(
        b.x, b.y, b.w, b.h, b.clip_x, b.clip_y, b.clip_w, b.clip_h, CULL_MARGIN,
    ) {
        return false;
    }
    let edge = b.left + b.w;
    let panel = NkPanel::new(b.panel);
    if edge > unsafe { panel.max_x() } {
        unsafe { panel.set_max_x(edge) };
    }
    true
}

unsafe extern "C" fn on_widget_render(self_ptr: isize, ctx: isize) {
    SEEN.fetch_add(1, Ordering::Relaxed);
    DRAWN.fetch_add(1, Ordering::Relaxed);
    let Some(orig) = (unsafe { read_trampoline::<NuiWidgetRenderFn>(&RENDER_ORIG) }) else {
        return;
    };
    if !K_ENABLED.bool_or(true) {
        unsafe { orig(self_ptr, ctx) };
        return;
    }
    let box_opt = unsafe { try_box(self_ptr, ctx) };
    if let Some(ref b) = box_opt
        && K_CULL.bool_or(true)
        && unsafe { offscreen(self_ptr, b) }
    {
        SKIPPED.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let overlay = unsafe { super::overlay::enter(self_ptr, ctx, box_opt.as_ref()) };
    unsafe { draw(orig, self_ptr, ctx, box_opt) };
    if let Some(pass) = overlay {
        unsafe { super::overlay::leave(&pass) };
    }
}

/// The widget's own `Render`, recorded as a hit candidate when the pointer is on it.
unsafe fn draw(orig: NuiWidgetRenderFn, self_ptr: isize, ctx: isize, box_opt: Option<WidgetBox>) {
    if crate::services::nui::hit_test::armed() && unsafe { crate::services::nui::hit_test::over_current(ctx) } {
        let hit_box = match box_opt {
            Some(b) => Some(b),
            None => unsafe { crate::services::nui::hit_test::query(self_ptr, ctx) },
        };
        if let Some(ref hb) = hit_box
            && unsafe { crate::services::nui::hit_test::inside(ctx, hb) }
        {
            super::overlay::note_hovered(self_ptr);
            crate::services::nui::hit_test::begin_widget(self_ptr, hb);
            unsafe { orig(self_ptr, ctx) };
            unsafe { crate::services::nui::hit_test::record(self_ptr, hb) };
            return;
        }
    }
    unsafe { orig(self_ptr, ctx) };
}

/// Activity counters read by `NuiService.Activity` (`Drawn`, `Counting`).
#[inline]
pub fn activity() -> (i64, bool) {
    (DRAWN.load(Ordering::Relaxed), COUNTING.load(Ordering::Acquire))
}

/// Read and reset cull statistics (`(hooked, skipped, seen)`) for `/nui`.
#[inline]
pub fn take_status() -> (bool, i64, i64) {
    let hooked = !RENDER_ORIG.load(Ordering::Acquire).is_null();
    let skipped = SKIPPED.swap(0, Ordering::Relaxed);
    let seen = SEEN.swap(0, Ordering::Relaxed);
    (hooked, skipped, seen)
}
