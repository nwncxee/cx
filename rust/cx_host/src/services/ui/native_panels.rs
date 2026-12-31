//! Movable native engine panels (`CGuiPanel`), snapping (both ways with CX and server NUI
//! windows), and height-handle snapping (`CGuiDragBar`).
//!
//! Hooks:
//! - `CGuiMan::UpdateAndRender` (chained): refreshes open panel list, maps every active
//!   `CSceneView` (primary + child viewports) to its owning `CGuiPanel`, collects
//!   viewport-clipped screen rects (from Alloy `DbGui` in DB mode, or directly from engine
//!   `Scene`/`Camera`/`Gob` in Vanilla GL mode), and updates panel screen offsets.
//! - `CGuiMan::HandleLMouseDown` (chained): arms pending drag when pressing a native panel's
//!   non-capturing frame/titlebar/background (or a panel-self captor like `CPanelAreaMap`).
//! - `CGuiDragBar::HandleLMouseDown` / `HandleMouseMoveCaptured` / `HandleLMouseUp`: snaps
//!   the 4 native height handles (chat windows, character sheet, DM chooser, DM creator) to
//!   screen edges, alignment grid, and all neighbouring windows.
//! - `Camera::UpscaleViewport`: applies panel screen offsets in Vanilla GL mode (Alloy DB mode
//!   calls `apply_upscale_for_alloy` directly from `GuiUpscale.Ask`).
//!
//! Pointer motion, mouse-up, Alt+drag, and focus-lost cancel are wired directly from
//! `services::ui::ui_input` so dragging a native panel works cleanly over CX/NUI windows.

use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use cx_core::math::scalar::{abs_f32, max_f32, min_f32};
use cx_core::nui::window_place::PlaceRect;
use cx_core::ui::native_panels::{
    CLICK_TARGET_CAPTOR, CLICK_TARGET_PASSIVE, MAX_NEIGHBOURS, MAX_PANELS, MAX_SCENES,
    NativePanelManager, PanelKey, apply_upscale_offset, is_excluded_scene_name,
    is_valid_panel_rect, is_window_scene_name, pick_l_mouse_down_target, union_rect,
};
use cx_core::ui::window_frame::{SnapSettings, effective_snap_settings, sync_snap_settings};

use crate::engine::builds;
use crate::engine::engine_gen::fns::{
    self, CameraUpscaleViewportFn, GuiDragBarHandleLMouseDownFn, GuiDragBarHandleLMouseUpFn,
    GuiDragBarHandleMouseMoveCapturedFn, GuiManHandleLMouseDownFn, GuiUpdateAndRenderFn,
};
use crate::engine::engine_gen::views::{
    CAurBehavior, CExoLinkedListInternal, CExoLinkedListNode, CGuiDragBar, CGuiMan, CGuiObject,
    CGuiPanel, CGuiViewport, CSceneView, Camera, Gob, Scene,
};
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::engine::symbols::resolve_sym;
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::nui::window_place as nui_place;
use crate::services::{read_slot, read_trampoline, store_opt_fn};

/// Fills `out` with CX's own open window rectangles; answers how many it wrote.
pub type CxRectsCb = unsafe extern "C" fn(out: *mut PlaceRect, cap: usize) -> usize;
/// Persists the encoded `ui.nativepos` string via `UiKnobs.NativePos.Set(...)` on the C# side.
pub type SavePosCb = unsafe extern "C" fn(ptr: *const u8, len: usize);

static K_NATIVE_MOVE: KnobRef = KnobRef::new(b"ui.nativemove");
static K_LOCK_WINDOWS: KnobRef = KnobRef::new(b"ui.lockwindows");
static K_EDGE_SNAP: KnobRef = KnobRef::new(b"ui.edgesnap");
static K_GRID_SNAP: KnobRef = KnobRef::new(b"ui.snap");
static K_GRID_PX: KnobRef = KnobRef::new(b"ui.gridpx");

static SLOT_UPDATE_RENDER: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_L_MOUSE_DOWN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_DRAG_DOWN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_DRAG_MOVE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_DRAG_UP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_UPSCALE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CB_CX_RECTS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_SAVE_POS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

const PANEL_STATE_MASK: u32 = 7;
const PANEL_STATE_SHOWN: u32 = 1;
const KMOD_ALT: i32 = 0x0300;

#[derive(Copy, Clone, Default)]
struct SceneBound {
    scene_ptr: isize,
    rect: PlaceRect,
}

#[derive(Copy, Clone, Default)]
struct SceneOwner {
    scene_ptr: isize,
    cam_ptr: isize,
    panel_ptr: isize,
}

struct NativePanelsState {
    armed: bool,
    in_module: bool,
    can_drag: bool,
    alloy_active: bool,
    gui_obj_base_down_fn: isize,
    subwindow_control_fn: isize,
    pending_release_captor: isize,
    mgr: NativePanelManager,
    /// Per-scene drawn screen bounds published by Alloy `DbGui` (render thread -> game thread).
    staging_bounds: [SceneBound; MAX_SCENES],
    staging_count: usize,
    published_bounds: [SceneBound; MAX_SCENES],
    published_count: usize,
    /// `(scene_ptr, cam_ptr) -> owning CGuiPanel*` refreshed each frame in `UpdateAndRender`.
    owners: [SceneOwner; MAX_SCENES],
    owner_count: usize,
}

impl NativePanelsState {
    const fn new() -> Self {
        Self {
            armed: false,
            in_module: false,
            can_drag: false,
            alloy_active: false,
            gui_obj_base_down_fn: 0,
            subwindow_control_fn: 0,
            pending_release_captor: 0,
            mgr: NativePanelManager::new(),
            staging_bounds: [SceneBound {
                scene_ptr: 0,
                rect: PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            }; MAX_SCENES],
            staging_count: 0,
            published_bounds: [SceneBound {
                scene_ptr: 0,
                rect: PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            }; MAX_SCENES],
            published_count: 0,
            owners: [SceneOwner { scene_ptr: 0, cam_ptr: 0, panel_ptr: 0 }; MAX_SCENES],
            owner_count: 0,
        }
    }

    fn find_owner(&self, cam_ptr: isize, scene_ptr: isize) -> isize {
        for i in 0..self.owner_count {
            let o = self.owners[i];
            if (cam_ptr != 0 && o.cam_ptr == cam_ptr) || (scene_ptr != 0 && o.scene_ptr == scene_ptr) {
                return o.panel_ptr;
            }
        }
        0
    }
}

static STATE: LazyGlobal<SpinMutex<NativePanelsState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<NativePanelsState> {
    STATE.get_or_init(|| SpinMutex::new(NativePanelsState::new()))
}

#[inline]
fn gui_man_ptr() -> isize {
    let slot = resolve_sym(SymId::GuiMan);
    if slot == 0 {
        0
    } else {
        unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(slot as usize)) }
    }
}

#[inline]
fn read_i32_sym(id: SymId) -> i32 {
    let slot = resolve_sym(id);
    if slot == 0 {
        0
    } else {
        unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<i32>(slot as usize)) }
    }
}

#[inline]
fn viewport_size() -> (i32, i32) {
    let gm = gui_man_ptr();
    if gm != 0 {
        let g = CGuiMan::new(gm);
        let (w, h) = unsafe { (g.vp_width(), g.vp_height()) };
        if w > 0 && h > 0 {
            return (w, h);
        }
    }
    let w = read_i32_sym(SymId::ScreenWidth);
    let h = read_i32_sym(SymId::ScreenHeight);
    (w.max(0), h.max(0))
}

#[inline]
fn gui_scale() -> f32 {
    if let Some(get) = fns::get_gui_scale() {
        let s = unsafe { get() };
        if s.is_finite() && s > 0.05 {
            return s;
        }
    }
    1.0
}

#[inline]
fn scale_milli(s: f32) -> i32 {
    (s * 1000.0 + 0.5) as i32
}

fn current_snap_settings(vp_w: i32, vp_h: i32) -> SnapSettings {
    let mut s = SnapSettings::off();
    sync_snap_settings(
        &mut s,
        K_GRID_SNAP.bool_or(false),
        K_GRID_PX.i32_or(0),
        K_EDGE_SNAP.bool_or(true),
        vp_w,
        vp_h,
    );
    s
}

fn active_snap_settings(vp_w: i32, vp_h: i32) -> SnapSettings {
    effective_snap_settings(
        current_snap_settings(vp_w, vp_h),
        crate::services::ui::ui_input::snap_suppressed(),
    )
}

#[inline]
fn enabled() -> bool {
    K_NATIVE_MOVE.bool_or(false)
}

/// Whether a press may begin to move a panel: moved panels keep their places while the player has windows locked.
#[inline]
fn can_begin_move() -> bool {
    enabled() && !K_LOCK_WINDOWS.bool_or(false)
}

/// Walks `CGuiObject::m_pParent` up to the root `CGuiPanel*` (returns 0 if none).
unsafe fn root_panel_of(mut obj: isize) -> isize {
    let mut best = 0isize;
    let mut hops = 0u32;
    while obj != 0 && hops < 16 {
        let g = CGuiObject::new(obj);
        let as_panel = unsafe { g.as_gui_panel() };
        if as_panel != 0 {
            best = as_panel;
        }
        obj = unsafe { g.parent() };
        hops += 1;
    }
    best
}

/// Checks whether `obj` is a `CGuiPanel` itself or a passive control (its `HandleLMouseDown`
/// vtable entry is the base no-op `CGuiObject::HandleLMouseDown`).
unsafe fn is_passive_frame(obj: isize, base_down_fn: isize) -> bool {
    if obj == 0 {
        return false;
    }
    let g = CGuiObject::new(obj);
    if unsafe { g.as_gui_panel() } != 0 {
        return true;
    }
    if base_down_fn == 0 {
        return false;
    }
    let vtbl = unsafe { core::ptr::read_unaligned(obj as *const isize) };
    if vtbl == 0 {
        return false;
    }
    let slot_off = builds::offset(LayoutId::GuiObjectHandleLMouseDownSlot);
    if slot_off < 0 {
        return false;
    }
    let fn_ptr = unsafe { core::ptr::read_unaligned((vtbl + slot_off) as *const isize) };
    fn_ptr == base_down_fn
}

/// Reads the `CSceneView` name bytes (up to 0x47 bytes).
unsafe fn scene_view_name(sv: isize, buf: &mut [u8; 72]) -> usize {
    if sv == 0 {
        return 0;
    }
    let ptr = CSceneView::new(sv).name_ptr();
    let mut n = 0usize;
    while n < 0x47 {
        let b = unsafe { *ptr.add(n) };
        if b == 0 {
            break;
        }
        buf[n] = b;
        n += 1;
    }
    n
}

/// Direct / name-based owner check for one `CSceneView*` against the active `CGuiPanel*` list.
unsafe fn direct_scene_view_owner(sv: isize, active_panels: &[isize]) -> isize {
    if sv == 0 {
        return 0;
    }
    // 1. Direct match on panel->m_pSceneView.
    for &p in active_panels {
        if unsafe { CGuiPanel::new(p).scene_view() } == sv {
            return p;
        }
    }
    // 2. Match any CGuiViewport registered in panel->m_aPanelEventObjects.
    let vp_rec_off = builds::offset(LayoutId::GuiViewportRecord);
    if vp_rec_off >= 0 {
        for &p in active_panels {
            let panel = CGuiPanel::new(p);
            let arr = unsafe { panel.panel_event_objects() };
            let cnt = unsafe { panel.panel_event_count() };
            if arr != 0 && cnt > 0 && cnt <= 256 {
                let ptr = arr as *const isize;
                for i in 0..(cnt as usize) {
                    let sub = unsafe { core::ptr::read_unaligned(ptr.add(i)) };
                    if sub != 0 && unsafe { CGuiViewport::new(sub).record() } == sv {
                        return p;
                    }
                }
            }
        }
    }
    // 3. Name-based pairing for engine resizebar viewports (`*_ResizebarViewport` -> panel).
    let mut nbuf = [0u8; 72];
    let nlen = unsafe { scene_view_name(sv, &mut nbuf) };
    let name = &nbuf[..nlen];
    if name.starts_with(b"CharSheet_ResizebarViewport") {
        for &p in active_panels {
            let psv = unsafe { CGuiPanel::new(p).scene_view() };
            let mut pbuf = [0u8; 72];
            let plen = unsafe { scene_view_name(psv, &mut pbuf) };
            if pbuf[..plen].starts_with(b"PNL_CHRSHT") {
                return p;
            }
        }
    } else if name.starts_with(b"DMChooser_ResizebarViewport") {
        for &p in active_panels {
            let psv = unsafe { CGuiPanel::new(p).scene_view() };
            let mut pbuf = [0u8; 72];
            let plen = unsafe { scene_view_name(psv, &mut pbuf) };
            if pbuf[..plen].starts_with(b"PNL_DM_CHOOSER") {
                return p;
            }
        }
    } else if name.starts_with(b"DMCreator_ResizebarViewport") {
        for &p in active_panels {
            let psv = unsafe { CGuiPanel::new(p).scene_view() };
            let mut pbuf = [0u8; 72];
            let plen = unsafe { scene_view_name(psv, &mut pbuf) };
            if pbuf[..plen].starts_with(b"PNL_DM_CREATOR") {
                return p;
            }
        }
    }
    0
}

/// Maps every active `CSceneView` in `g_pGuiMan->m_aSceneViews` to its owning active `CGuiPanel*`,
/// checking: (1) direct panel/event-object/resizebar ownership, then (2) multi-hop `CAurBehaviorSubwindow`
/// camera -> target Gob -> parent Scene chain (covers tab/page sub-viewports such as Character Sheet
/// Skills/Feats/Spells, Journal quest trees, Store, Spellbook, Save/Load in both Alloy and Vanilla).
/// Answers 0 when neither finds one, which leaves the view where the engine drew it.
///
/// Never look for the owner through `Gob::m_pExternalData`: it is an untyped pointer that need not be a
/// `CGuiObject`. On the level-up skill page some gobs hold a stack address there (external data type 0),
/// and a virtual call on one crashed the client.
unsafe fn map_scene_view_owner(
    sv: isize,
    all_svs: &[isize],
    active_panels: &[isize],
    subwindow_control_fn: isize,
) -> isize {
    if sv == 0 {
        return 0;
    }
    let direct = unsafe { direct_scene_view_owner(sv, active_panels) };
    if direct != 0 {
        return direct;
    }
    // Follow CAurBehaviorSubwindow -> target Gob -> parent Scene (up to 4 hops for nested viewports).
    // Only that class is known to keep a Gob in the target field, so without its Control to compare, follow none.
    let can_follow = subwindow_control_fn != 0
        && builds::has_offset(LayoutId::SeamCameraGobSub)
        && builds::has_offset(LayoutId::GobAttach)
        && builds::has_offset(LayoutId::BehaviorTarget)
        && builds::has_offset(LayoutId::BehaviorControlSlot)
        && builds::has_offset(LayoutId::GobScene);
    if can_follow {
        let mut cur_sv = sv;
        for _ in 0..4 {
            let cam_ptr = unsafe { CSceneView::new(cur_sv).camera() };
            if cam_ptr == 0 {
                break;
            }
            let cam_gob = Camera::new(cam_ptr).seam_gob_sub_ptr() as isize;
            let beh: CAurBehavior = unsafe { Gob::new(cam_gob).attach() };
            if beh.is_null() {
                break;
            }
            if unsafe { beh.control_fn() } != subwindow_control_fn {
                break;
            }
            let target = unsafe { beh.target() };
            if target.is_null() {
                break;
            }
            let parent_scene = unsafe { target.scene() };
            if parent_scene == 0 {
                break;
            }
            let mut next_sv = 0isize;
            for &cand in all_svs {
                if cand != 0 && cand != cur_sv && unsafe { CSceneView::new(cand).scene() } == parent_scene {
                    next_sv = cand;
                    break;
                }
            }
            if next_sv == 0 {
                break;
            }
            let owner = unsafe { direct_scene_view_owner(next_sv, active_panels) };
            if owner != 0 {
                return owner;
            }
            cur_sv = next_sv;
        }
    }
    0
}

/// Computes the viewport-clipped drawn screen rectangle of a single `CSceneView` in Vanilla GL
/// mode (when Alloy's `DbGui` is not active), projecting every visible `Gob`'s world AABB
/// through the camera's ortho + `UpscaleViewport` transform and clipping to the camera viewport.
unsafe fn measure_vanilla_scene_view(sv: isize, vp_w: f32, vp_h: f32) -> Option<PlaceRect> {
    if sv == 0 || vp_w <= 0.0 || vp_h <= 0.0 {
        return None;
    }
    let view = CSceneView::new(sv);
    let scene_ptr = unsafe { view.scene() };
    let cam_ptr = unsafe { view.camera() };
    if scene_ptr == 0 || cam_ptr == 0 {
        return None;
    }
    let cam = Camera::new(cam_ptr);
    if unsafe { cam.view_angle() } > 0.0 {
        return None;
    }
    let mut vp = [0.0f32, 0.0, vp_w, vp_h];
    let mut cam_vp = unsafe { [cam.view_x(), cam.view_y(), cam.view_w(), cam.view_h()] };
    let mut out = [0.0f32; 10];
    let has_sub = cam_vp[2] != 0.0 || cam_vp[3] != 0.0;
    let upscaled = if let Some(orig) = unsafe { read_trampoline::<CameraUpscaleViewportFn>(&ORIG_UPSCALE) } {
        // Call the unshifted original so Vanilla GL measures unshifted base_rect, matching Alloy DbGui.
        unsafe { orig(cam_ptr, vp.as_mut_ptr(), cam_vp.as_mut_ptr(), out.as_mut_ptr()) != 0 }
    } else {
        false
    };

    let (vx, vy, vw, vh) = if has_sub {
        if upscaled { (out[0], out[1], out[2], out[3]) } else { (cam_vp[0], cam_vp[1], cam_vp[2], cam_vp[3]) }
    } else {
        (0.0, 0.0, vp_w, vp_h)
    };
    if vw <= 0.0 || vh <= 0.0 {
        return None;
    }
    let (scale, off_x, off_y) = if upscaled && out[4] >= 1.0 && out[4] <= 7.0 {
        (if out[9] > 0.0 { out[9] } else { 1.0 }, out[5], out[6])
    } else {
        (1.0, 0.0, 0.0)
    };
    let cam_pos = unsafe { cam.pos() };
    let (cx, cy) = (cam_pos.x, cam_pos.y);

    let clip_x0 = max_f32(vx, 0.0);
    let clip_x1 = min_f32(vx + vw, vp_w);
    let clip_y0 = max_f32(vy, 0.0);
    let clip_y1 = min_f32(vy + vh, vp_h);
    if clip_x1 <= clip_x0 || clip_y1 <= clip_y0 {
        return None;
    }

    let scene = Scene::new(scene_ptr);
    let gobs = unsafe { scene.gobs() };
    let count = unsafe { scene.gob_count() };
    if gobs == 0 || count <= 0 {
        return None;
    }
    let ptr = gobs as *const isize;
    let lim = (count as usize).min(512);
    let mut acc: Option<PlaceRect> = None;
    for i in 0..lim {
        let gp = unsafe { core::ptr::read_unaligned(ptr.add(i)) };
        if gp == 0 {
            continue;
        }
        let g = Gob::new(gp);
        if unsafe { g.alpha() } <= 0.001 || unsafe { g.in_view() } == 0 {
            continue;
        }
        let pos = unsafe { g.position() };
        let bmin = unsafe { g.bounds_min() };
        let bmax = unsafe { g.bounds_max() };
        if !bmin.x.is_finite() || !bmax.x.is_finite() || bmax.x < bmin.x || bmax.y < bmin.y {
            continue;
        }
        let wx0 = pos.x + bmin.x;
        let wx1 = pos.x + bmax.x;
        let wy0 = pos.y + bmin.y;
        let wy1 = pos.y + bmax.y;
        let sx0 = vx + (wx0 * 100.0 - off_x) * scale - cx * 100.0;
        let sx1 = vx + (wx1 * 100.0 - off_x) * scale - cx * 100.0;
        let sy0 = vy + (wy0 * 100.0 - off_y) * scale - cy * 100.0;
        let sy1 = vy + (wy1 * 100.0 - off_y) * scale - cy * 100.0;
        let rx0 = max_f32(min_f32(sx0, sx1), clip_x0);
        let rx1 = min_f32(max_f32(sx0, sx1), clip_x1);
        let ry0 = max_f32(min_f32(sy0, sy1), clip_y0);
        let ry1 = min_f32(max_f32(sy0, sy1), clip_y1);
        if rx1 > rx0 && ry1 > ry0 {
            acc = union_rect(acc, PlaceRect { x: rx0, y: vp_h - ry1, w: rx1 - rx0, h: ry1 - ry0 });
        }
    }
    acc
}

fn gather_external_neighbours(out: &mut [PlaceRect; MAX_NEIGHBOURS], mut n: usize) -> usize {
    if n < MAX_NEIGHBOURS {
        let room = MAX_NEIGHBOURS - n;
        let got = unsafe { nui_place::window_rects(out.as_mut_ptr().add(n), room) }.min(room);
        n += got;
    }
    if n < MAX_NEIGHBOURS
        && let Some(cb) = unsafe { read_trampoline::<CxRectsCb>(&CB_CX_RECTS) }
    {
        let room = MAX_NEIGHBOURS - n;
        let got = unsafe { cb(out.as_mut_ptr().add(n), room) }.min(room);
        n += got;
    }
    n
}

fn emit_saved(encoded: &str) {
    let Some(cb) = (unsafe { read_trampoline::<SavePosCb>(&CB_SAVE_POS) }) else {
        return;
    };
    unsafe { cb(encoded.as_ptr(), encoded.len()) };
}

fn point_in_any_nui_window(px: f32, py: f32) -> bool {
    let mut rects = [PlaceRect::default(); 32];
    let n = unsafe { nui_place::window_rects(rects.as_mut_ptr(), rects.len()) };
    for r in &rects[..n] {
        if px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h {
            return true;
        }
    }
    false
}

// ---------------------------------------------------------------------------
// Public API (called from FFI, Alloy GuiUpscale/DbGui, UiInput, and NuiWindowPlace)
// ---------------------------------------------------------------------------

/// Initializes hooks and callbacks for native panel moving & snapping.
pub fn init(ctx: &mut HostContext<'_>, cx_rects_cb: Option<CxRectsCb>, save_pos_cb: Option<SavePosCb>) -> bool {
    store_opt_fn(&CB_CX_RECTS, cx_rects_cb);
    store_opt_fn(&CB_SAVE_POS, save_pos_cb);

    let ok_classes = crate::services::require_classes(
        ctx,
        &["CGuiMan", "CGuiPanel", "CGuiObject", "CGuiDragBar", "CSceneView"],
        "NativePanels",
    );
    if !ok_classes {
        ctx.log.always("NativePanels: required GUI layout rows missing -- native panel move/snap disabled");
        return false;
    }

    let slot_ur = unsafe { ctx.hooks.chain_gui_update_and_render(on_update_and_render, 0) };
    SLOT_UPDATE_RENDER.store(slot_ur.cast(), core::sync::atomic::Ordering::Release);

    let slot_md = unsafe { ctx.hooks.chain_gui_man_handle_l_mouse_down(on_gui_l_mouse_down, 0) };
    SLOT_L_MOUSE_DOWN.store(slot_md.cast(), core::sync::atomic::Ordering::Release);

    let orig_dd = unsafe { ctx.hooks.install_gui_drag_bar_handle_l_mouse_down(on_drag_bar_down) };
    store_opt_fn(&ORIG_DRAG_DOWN, orig_dd);
    let orig_dm = unsafe { ctx.hooks.install_gui_drag_bar_handle_mouse_move_captured(on_drag_bar_move) };
    store_opt_fn(&ORIG_DRAG_MOVE, orig_dm);
    let orig_du = unsafe { ctx.hooks.install_gui_drag_bar_handle_l_mouse_up(on_drag_bar_up) };
    store_opt_fn(&ORIG_DRAG_UP, orig_du);

    let orig_up = unsafe { ctx.hooks.install_camera_upscale_viewport(on_camera_upscale_viewport) };
    store_opt_fn(&ORIG_UPSCALE, orig_up);

    let base_down = resolve_sym(SymId::GuiObjectHandleLMouseDown);
    let subwin_ctrl = resolve_sym(SymId::SubwindowControl);
    let ok = !slot_ur.is_null() && !slot_md.is_null();
    {
        let mut st = state_lock().lock();
        st.armed = ok;
        st.gui_obj_base_down_fn = base_down;
        st.subwindow_control_fn = subwin_ctrl;
    }
    if ok {
        ctx.log.info("NativePanels: armed (movable panels, two-way snapping, height-handle snapping)");
    } else {
        ctx.log.always("NativePanels: CGuiMan hooks did not install -- native panel move/snap disabled");
    }
    ok
}

pub fn set_runtime_flags(in_module: bool, in_game: bool, alloy_active: bool) {
    let mut st = state_lock().lock();
    if st.can_drag && !in_game {
        st.mgr.cancel_drag();
        st.mgr.height.active = false;
        st.pending_release_captor = 0;
    }
    if st.in_module && !in_module {
        st.mgr.clear_live();
        st.owner_count = 0;
        st.published_count = 0;
        st.staging_count = 0;
        st.pending_release_captor = 0;
    }
    st.in_module = in_module;
    st.can_drag = in_game;
    st.alloy_active = alloy_active;
}

pub fn set_enabled(on: bool) {
    if !on {
        let mut st = state_lock().lock();
        st.mgr.clear_live_offsets();
        st.pending_release_captor = 0;
    }
}

pub fn load_saved_positions(text: &str) {
    state_lock().lock().mgr.decode_saved(text);
}

pub fn reset_saved_positions() {
    {
        let mut st = state_lock().lock();
        st.mgr.reset_all();
        st.pending_release_captor = 0;
    }
    emit_saved("");
}

/// True while the player is dragging a native panel or a native height handle (shows alignment grid).
pub fn placing() -> bool {
    state_lock().try_lock().is_some_and(|st| st.armed && st.can_drag && enabled() && st.mgr.is_placing())
}

/// Fast check for `GuiUpscale.Ask`: true when any native panel has an active offset.
pub fn has_offsets() -> bool {
    state_lock()
        .try_lock()
        .is_some_and(|st| st.armed && st.in_module && enabled() && st.mgr.has_any_offset())
}

/// Exports all open native panels' viewport-clipped screen rects for CX and server NUI snapping.
///
/// # Safety
/// `out` must be valid for `cap` writes.
pub unsafe fn window_rects(out: *mut PlaceRect, cap: usize) -> usize {
    if out.is_null() || cap == 0 || !enabled() {
        return 0;
    }
    let Some(st) = state_lock().try_lock() else {
        return 0;
    };
    if !st.armed || !st.in_module {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(out, cap) };
    st.mgr.collect_rects(0, slice)
}

/// Called by Alloy `GuiUpscale.Ask` after the engine's `Camera::UpscaleViewport` (or when
/// `guiScale == 1` and `has_offsets()` is true). Applies the owning panel's screen offset in place
/// and returns `(valid, applied_dx, applied_dy_gl)`.
pub fn apply_upscale_for_alloy(
    cam_facade: isize,
    scene_facade: isize,
    vp: [f32; 4],
    cam_vp: [f32; 4],
    orig_valid: bool,
    out: &mut [f32; 10],
) -> (bool, f32, f32) {
    if !enabled() {
        return (orig_valid, 0.0, 0.0);
    }
    let Some(st) = state_lock().try_lock() else {
        return (orig_valid, 0.0, 0.0);
    };
    if !st.armed || !st.in_module {
        return (orig_valid, 0.0, 0.0);
    }
    let owner = st.find_owner(cam_facade, scene_facade);
    if owner == 0 {
        return (orig_valid, 0.0, 0.0);
    }
    let Some((dx, dy_gl)) = st.mgr.offset_for_panel(owner) else {
        return (orig_valid, 0.0, 0.0);
    };
    let ok = apply_upscale_offset(vp, cam_vp, orig_valid, out, dx, dy_gl);
    (ok, dx, dy_gl)
}

/// Begins a new Alloy `DbGui` frame's scene-bounds accumulation (render thread).
pub fn scene_bounds_begin() {
    state_lock().lock().staging_count = 0;
}

/// Records one drawn GUI scene's clipped screen rectangle during Alloy `DbGui.Draw` (render thread).
pub fn scene_bounds_add(scene_ptr: isize, x: f32, y: f32, w: f32, h: f32) {
    if scene_ptr == 0 || !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut st = state_lock().lock();
    let r = PlaceRect { x, y, w, h };
    for i in 0..st.staging_count {
        if st.staging_bounds[i].scene_ptr == scene_ptr {
            if let Some(u) = union_rect(Some(st.staging_bounds[i].rect), r) {
                st.staging_bounds[i].rect = u;
            }
            return;
        }
    }
    if st.staging_count < MAX_SCENES {
        let idx = st.staging_count;
        st.staging_bounds[idx] = SceneBound { scene_ptr, rect: r };
        st.staging_count += 1;
    }
}

/// Publishes the completed frame's scene bounds for the game thread (render thread).
pub fn scene_bounds_commit() {
    let mut st = state_lock().lock();
    let st = &mut *st;
    let n = st.staging_count;
    st.published_bounds[..n].copy_from_slice(&st.staging_bounds[..n]);
    st.published_count = n;
}

// ---------------------------------------------------------------------------
// Input integration (called from `services::ui::ui_input`)
// ---------------------------------------------------------------------------

/// Handles `SDL_MOUSEMOTION` in `ui_input.rs`. Returns `true` while dragging a native panel
/// (consuming the event so CX/NUI/world do not interfere).
pub fn on_sdl_mouse_motion(mx: i32, my: i32) -> bool {
    if !enabled() {
        return false;
    }
    let (vp_w, vp_h) = viewport_size();
    let snap = active_snap_settings(vp_w, vp_h);
    let mut buf = [PlaceRect::default(); MAX_NEIGHBOURS];
    let promoted_info = {
        let mut st = state_lock().lock();
        if !st.armed || !st.can_drag {
            return false;
        }
        let (promoted, dragging) = st.mgr.on_pointer_move(mx as f32, my as f32);
        if !dragging {
            return false;
        }
        if promoted {
            let captor = st.pending_release_captor;
            st.pending_release_captor = 0;
            let panel_ptr = st.mgr.drag.panel_ptr;
            let native_n = st.mgr.collect_rects(panel_ptr, &mut buf);
            Some((captor, native_n))
        } else {
            st.mgr.apply_drag_step(mx as f32, my as f32, &snap, vp_w as f32, vp_h as f32);
            None
        }
    };
    if let Some((captor, native_n)) = promoted_info {
        if captor != 0 {
            let gm = gui_man_ptr();
            if gm != 0 {
                unsafe { CGuiMan::new(gm).gui_man_release_mouse(captor) };
            }
        }
        let n = gather_external_neighbours(&mut buf, native_n);
        let mut st = state_lock().lock();
        st.mgr.set_drag_neighbours(&buf[..n]);
        st.mgr.apply_drag_step(mx as f32, my as f32, &snap, vp_w as f32, vp_h as f32);
    }
    true
}

/// Re-applies the active native panel drag step when Shift is pressed or released mid-drag
/// without moving the pointer. Returns `true` if a native panel drag was updated.
pub fn on_shift_changed() -> bool {
    if !enabled() {
        return false;
    }
    let (vp_w, vp_h) = viewport_size();
    let snap = active_snap_settings(vp_w, vp_h);
    let mut st = state_lock().lock();
    if !st.armed || !st.can_drag {
        return false;
    }
    st.mgr.reapply_drag_step(&snap, vp_w as f32, vp_h as f32)
}

/// Handles `SDL_MOUSEBUTTONDOWN` with Alt held after CX windows declined. Starts an immediate
/// drag on the topmost native panel under `(mx, my)` (if not covered by a server NUI window).
pub fn on_sdl_alt_mouse_down(btn: u8, mods: i32, mx: i32, my: i32) -> bool {
    if btn != 1 || (mods & KMOD_ALT) == 0 || !can_begin_move() {
        return false;
    }
    if point_in_any_nui_window(mx as f32, my as f32) {
        return false;
    }
    let gm = gui_man_ptr();
    let hit_panel = if gm != 0 {
        let h = unsafe { CGuiMan::new(gm).hit_object() };
        if h != 0 { unsafe { root_panel_of(h) } } else { 0 }
    } else {
        0
    };
    let mut buf = [PlaceRect::default(); MAX_NEIGHBOURS];
    let native_n = {
        let mut st = state_lock().lock();
        if !st.armed || !st.can_drag {
            return false;
        }
        let picked = if hit_panel != 0 {
            st.mgr.start_immediate_panel(hit_panel, mx as f32, my as f32)
        } else {
            None
        }
        .or_else(|| st.mgr.start_immediate_at(mx as f32, my as f32));
        let Some(panel_ptr) = picked else {
            return false;
        };
        st.pending_release_captor = 0;
        st.mgr.collect_rects(panel_ptr, &mut buf)
    };
    let n = gather_external_neighbours(&mut buf, native_n);
    state_lock().lock().mgr.set_drag_neighbours(&buf[..n]);
    true
}

/// Handles `SDL_MOUSEBUTTONUP` in `ui_input.rs`. Returns `true` if a native panel drag finished.
pub fn on_sdl_mouse_up(btn: u8) -> bool {
    if btn != 1 {
        return false;
    }
    let (vp_w, vp_h) = viewport_size();
    let sm = scale_milli(gui_scale());
    let encoded = {
        let mut st = state_lock().lock();
        st.pending_release_captor = 0;
        if st.mgr.end_drag(vp_w, vp_h, sm) {
            Some(st.mgr.encode_saved())
        } else {
            None
        }
    };
    if let Some(s) = encoded {
        emit_saved(&s);
        true
    } else {
        false
    }
}

/// Cancels any pending or active native panel drag on window focus loss.
pub fn on_focus_lost() {
    let mut st = state_lock().lock();
    st.mgr.cancel_drag();
    st.mgr.height.active = false;
    st.pending_release_captor = 0;
}

// ---------------------------------------------------------------------------
// Engine hooks
// ---------------------------------------------------------------------------

unsafe extern "C" fn on_update_and_render(gm: isize, dt: f32) -> i64 {
    if gm != 0 {
        if enabled() {
            refresh_panels(gm);
        } else if let Some(mut st) = state_lock().try_lock()
            && (st.mgr.is_placing() || st.mgr.has_any_offset())
        {
            st.mgr.clear_live_offsets();
            st.pending_release_captor = 0;
        }
    }
    if let Some(next) = unsafe { read_slot::<GuiUpdateAndRenderFn>(&SLOT_UPDATE_RENDER) } {
        unsafe { next(gm, dt) }
    } else {
        0
    }
}

/// Visits every shown `CGuiPanel` with its scene's name, until `visit` answers false.
unsafe fn each_shown_panel(gm: &CGuiMan, mut visit: impl FnMut(isize, &[u8]) -> bool) {
    let list_ptr = unsafe { gm.active_panels() };
    if list_ptr == 0 {
        return;
    }
    let internal = unsafe { core::ptr::read_unaligned(list_ptr as *const isize) };
    if internal == 0 {
        return;
    }
    let overlay_sv = unsafe { gm.overlay_scene_view() };
    let mouse_sv = unsafe { gm.mouse_overlay_scene_view() };
    let panels = CExoLinkedListInternal::new(internal);
    let mut node = unsafe { panels.head() }.ptr;
    let mut seen = 0usize;
    while node != 0 && seen < 256 {
        let n = CExoLinkedListNode::new(node);
        let p = unsafe { n.data() }.ptr;
        node = unsafe { n.next() }.ptr;
        seen += 1;
        if p == 0 {
            continue;
        }
        let panel = CGuiPanel::new(p);
        if (unsafe { panel.state() } & PANEL_STATE_MASK) != PANEL_STATE_SHOWN {
            continue;
        }
        let sv = unsafe { panel.scene_view() };
        if sv == 0 || sv == overlay_sv || sv == mouse_sv {
            continue;
        }
        let mut nbuf = [0u8; 72];
        let nlen = unsafe { scene_view_name(sv, &mut nbuf) };
        if !visit(p, &nbuf[..nlen]) {
            return;
        }
    }
}

/// Whether the game has one of its own windows open for the player to work in, or a modal box up.
pub fn stock_window_open() -> bool {
    let (armed, in_module) = {
        let st = state_lock().lock();
        (st.armed, st.in_module)
    };
    let gm_ptr = gui_man_ptr();
    if !armed || !in_module || gm_ptr == 0 {
        return false;
    }
    let gm = CGuiMan::new(gm_ptr);
    if unsafe { gm.modal_count() } > 0 {
        return true;
    }
    let mut open = false;
    unsafe {
        each_shown_panel(&gm, |_, name| {
            open = is_window_scene_name(name);
            !open
        });
    }
    open
}

fn refresh_panels(gm_ptr: isize) {
    let (vp_w, vp_h) = viewport_size();
    let sm = scale_milli(gui_scale());

    // Snapshot state flags quickly, read engine lists without holding lock across callbacks.
    let (armed, in_module, alloy_active, subwin_ctrl) = {
        let st = state_lock().lock();
        (st.armed, st.in_module, st.alloy_active, st.subwindow_control_fn)
    };
    if !armed || !in_module || vp_w <= 0 || vp_h <= 0 {
        return;
    }

    let gm = CGuiMan::new(gm_ptr);
    let overlay_sv = unsafe { gm.overlay_scene_view() };
    let mouse_sv = unsafe { gm.mouse_overlay_scene_view() };

    // 1. Collect all active, shown, non-excluded CGuiPanels.
    let mut panel_ptrs = [0isize; MAX_PANELS];
    let mut panel_keys = [PanelKey::empty(); MAX_PANELS];
    let mut panel_count = 0usize;

    unsafe {
        each_shown_panel(&gm, |p, name| {
            let key = if is_excluded_scene_name(name) { PanelKey::empty() } else { PanelKey::from_scene_name(name) };
            if !key.is_empty() {
                panel_ptrs[panel_count] = p;
                panel_keys[panel_count] = key;
                panel_count += 1;
            }
            panel_count < MAX_PANELS
        });
    }

    // 2. Map every active CSceneView to its owning CGuiPanel and union drawn scene bounds.
    let mut owners = [SceneOwner::default(); MAX_SCENES];
    let mut owner_count = 0usize;
    let mut panel_rects: [Option<PlaceRect>; MAX_PANELS] = [None; MAX_PANELS];

    let sv_arr = unsafe { gm.scene_views() };
    let sv_cnt = unsafe { gm.scene_view_count() };
    if sv_arr != 0 && sv_cnt > 0 {
        let lim = (sv_cnt as usize).min(MAX_SCENES);
        let sv_ptr = sv_arr as *const isize;
        let mut all_svs = [0isize; MAX_SCENES];
        for i in 0..lim {
            all_svs[i] = unsafe { core::ptr::read_unaligned(sv_ptr.add(i)) };
        }
        let st_guard = state_lock().lock();
        let pub_bounds = st_guard.published_bounds;
        let pub_count = st_guard.published_count;
        drop(st_guard);

        for i in 0..lim {
            let sv = all_svs[i];
            if sv == 0 || sv == overlay_sv || sv == mouse_sv {
                continue;
            }
            let view = CSceneView::new(sv);
            let scene_ptr = unsafe { view.scene() };
            let cam_ptr = unsafe { view.camera() };
            let owner = unsafe {
                map_scene_view_owner(sv, &all_svs[..lim], &panel_ptrs[..panel_count], subwin_ctrl)
            };
            if owner == 0 {
                continue;
            }
            if owner_count < MAX_SCENES {
                owners[owner_count] = SceneOwner { scene_ptr, cam_ptr, panel_ptr: owner };
                owner_count += 1;
            }
            let measured = if alloy_active {
                let mut found = None;
                for j in 0..pub_count {
                    if pub_bounds[j].scene_ptr == scene_ptr {
                        found = Some(pub_bounds[j].rect);
                        break;
                    }
                }
                found
            } else {
                unsafe { measure_vanilla_scene_view(sv, vp_w as f32, vp_h as f32) }
            };
            if let Some(r) = measured {
                for k in 0..panel_count {
                    if panel_ptrs[k] == owner {
                        panel_rects[k] = union_rect(panel_rects[k], r);
                        break;
                    }
                }
            }
        }
    }

    // 3. Commit owner map and sync NativePanelManager.
    let mut sync_in = [(0isize, PanelKey::empty(), None::<PlaceRect>); MAX_PANELS];
    for k in 0..panel_count {
        sync_in[k] = (panel_ptrs[k], panel_keys[k], panel_rects[k]);
    }
    let mut st = state_lock().lock();
    st.owners[..owner_count].copy_from_slice(&owners[..owner_count]);
    st.owner_count = owner_count;
    st.mgr.sync_frame(&sync_in[..panel_count], vp_w, vp_h, sm);
}

unsafe extern "C" fn on_gui_l_mouse_down(gm_ptr: isize, dbl_click: i32) -> i32 {
    let Some(next) = (unsafe { read_slot::<GuiManHandleLMouseDownFn>(&SLOT_L_MOUSE_DOWN) }) else {
        return 0;
    };
    let had_captor = gm_ptr != 0 && unsafe { CGuiMan::new(gm_ptr).mouse_capture() } != 0;
    let ret = unsafe { next(gm_ptr, dbl_click) };
    if ret == 0 || gm_ptr == 0 || had_captor || !can_begin_move() {
        return ret;
    }

    let (vp_w, vp_h) = viewport_size();
    let gm = CGuiMan::new(gm_ptr);
    let captor = unsafe { gm.mouse_capture() };
    let hit = unsafe { gm.hit_object() };
    let px = unsafe { gm.mouse_x() } as f32;
    let py = (vp_h - unsafe { gm.mouse_y() }) as f32;

    let mut st = state_lock().lock();
    if !st.armed || !st.can_drag {
        return ret;
    }
    let base_down = st.gui_obj_base_down_fn;

    match pick_l_mouse_down_target(had_captor, captor, hit) {
        (CLICK_TARGET_CAPTOR, c) => {
            // Allow dragging a panel that captures mouse on its own frame (e.g. CPanelAreaMap),
            // cancelling its capture only if the pointer actually passes the drag deadzone.
            let as_panel = unsafe { CGuiObject::new(c).as_gui_panel() };
            if as_panel == c && st.mgr.arm_pending(c, px, py) {
                st.pending_release_captor = c;
            }
        }
        (CLICK_TARGET_PASSIVE, clicked) => {
            if unsafe { is_passive_frame(clicked, base_down) } {
                let panel = unsafe { root_panel_of(clicked) };
                if panel != 0 {
                    st.pending_release_captor = 0;
                    let _ = st.mgr.arm_pending(panel, px, py);
                }
            }
        }
        _ => {}
    }
    let _ = vp_w;
    ret
}

unsafe extern "C" fn on_drag_bar_down(bar: isize) {
    if let Some(orig) = unsafe { read_trampoline::<GuiDragBarHandleLMouseDownFn>(&ORIG_DRAG_DOWN) } {
        unsafe { orig(bar) };
    }
    if bar == 0 || !enabled() {
        return;
    }
    let panel = unsafe { root_panel_of(bar) };
    if panel == 0 {
        return;
    }
    let gm_ptr = gui_man_ptr();
    if gm_ptr == 0 {
        return;
    }
    let (_, vp_h) = viewport_size();
    let press_top_y = (vp_h - unsafe { CGuiMan::new(gm_ptr).mouse_y() }) as f32;
    // Chat window calls SetDragTarget(bar, chatWindow) -> dragged_model == panel->model (top edge).
    // CGuiResizeBar (char sheet, DM chooser/creator) calls SetDragTarget(bar, bar) -> bottom edge.
    let dragged_model = unsafe { CGuiDragBar::new(bar).dragged_model() };
    let panel_model = unsafe { CGuiObject::new(panel).model() };
    let is_top_edge = dragged_model != 0 && dragged_model == panel_model;

    let mut buf = [PlaceRect::default(); MAX_NEIGHBOURS];
    let native_n = {
        let st = state_lock().lock();
        if !st.armed || !st.can_drag {
            return;
        }
        st.mgr.collect_rects(panel, &mut buf)
    };
    let n = gather_external_neighbours(&mut buf, native_n);
    state_lock().lock().mgr.begin_height_drag(bar, panel, is_top_edge, press_top_y, &buf[..n]);
}

unsafe extern "C" fn on_drag_bar_move(bar: isize, mx: i32, my: i32) {
    let Some(orig) = (unsafe { read_trampoline::<GuiDragBarHandleMouseMoveCapturedFn>(&ORIG_DRAG_MOVE) }) else {
        return;
    };
    if bar == 0 || !enabled() {
        unsafe { orig(bar, mx, my) };
        return;
    }
    let (vp_w, vp_h) = viewport_size();
    let snap = active_snap_settings(vp_w, vp_h);
    let s = gui_scale();
    let delta_top = {
        let st = state_lock().lock();
        if st.armed && st.can_drag {
            st.mgr.height_drag_snap_delta_top(bar, (vp_h - my) as f32, &snap, vp_h as f32, s)
        } else {
            0.0
        }
    };
    if abs_f32(delta_top) >= 0.01 {
        // Temporarily bias CGuiDragBar::m_vDragOffset.y so the engine applies its own min/max
        // clamps and viewport layout on the clamped/snapped height, without touching m_pMouseModel.
        let scene_dy = (-delta_top * 0.01) / s;
        let off_ptr = CGuiDragBar::new(bar).drag_offset_y_ptr();
        let saved = unsafe { core::ptr::read_unaligned(off_ptr) };
        unsafe { core::ptr::write_unaligned(off_ptr, saved + scene_dy) };
        unsafe { orig(bar, mx, my) };
        unsafe { core::ptr::write_unaligned(off_ptr, saved) };
    } else {
        unsafe { orig(bar, mx, my) };
    }
}

unsafe extern "C" fn on_drag_bar_up(bar: isize) {
    if let Some(orig) = unsafe { read_trampoline::<GuiDragBarHandleLMouseUpFn>(&ORIG_DRAG_UP) } {
        unsafe { orig(bar) };
    }
    if bar == 0 {
        return;
    }
    let (vp_w, vp_h) = viewport_size();
    let sm = scale_milli(gui_scale());
    let encoded = {
        let mut st = state_lock().lock();
        if st.mgr.end_height_drag(bar, vp_w, vp_h, sm) {
            Some(st.mgr.encode_saved())
        } else {
            None
        }
    };
    if let Some(s) = encoded {
        emit_saved(&s);
    }
}

unsafe extern "C" fn on_camera_upscale_viewport(
    cam: isize,
    vp: *mut f32,
    cam_vp: *mut f32,
    out: *mut f32,
) -> u8 {
    let orig_ret = if let Some(orig) = unsafe { read_trampoline::<CameraUpscaleViewportFn>(&ORIG_UPSCALE) } {
        unsafe { orig(cam, vp, cam_vp, out) }
    } else {
        0
    };
    if cam == 0 || vp.is_null() || cam_vp.is_null() || out.is_null() || !enabled() {
        return orig_ret;
    }
    let Some(st) = state_lock().try_lock() else {
        return orig_ret;
    };
    // In Alloy DB mode `GuiUpscale.Ask` calls `apply_upscale_for_alloy` directly (to avoid
    // double-applying through GuiUpscale's scratch Camera shell).
    if !st.armed || !st.in_module || st.alloy_active {
        return orig_ret;
    }
    let scene = unsafe { Camera::new(cam).scene() }.ptr;
    let owner = st.find_owner(cam, scene);
    if owner == 0 {
        return orig_ret;
    }
    let Some((dx, dy_gl)) = st.mgr.offset_for_panel(owner) else {
        return orig_ret;
    };
    let vp_arr = unsafe { [*vp, *vp.add(1), *vp.add(2), *vp.add(3)] };
    let cv_arr = unsafe { [*cam_vp, *cam_vp.add(1), *cam_vp.add(2), *cam_vp.add(3)] };
    let mut out_arr = [0.0f32; 10];
    if orig_ret != 0 {
        for i in 0..10 {
            out_arr[i] = unsafe { *out.add(i) };
        }
    }
    let ok = apply_upscale_offset(vp_arr, cv_arr, orig_ret != 0, &mut out_arr, dx, dy_gl);
    if ok {
        for i in 0..10 {
            unsafe { *out.add(i) = out_arr[i] };
        }
        1
    } else {
        0
    }
}

/// Diagnostic snapshot of live open native panels (for live tests / `/alloy` or self-checks).
pub fn debug_live_count() -> usize {
    state_lock().try_lock().map_or(0, |st| st.mgr.live_count)
}

/// Copies up to `cap` live panel entries `(key_bytes, rect)` for diagnostics.
pub fn debug_live_panel(index: usize, key_out: &mut [u8], rect_out: &mut PlaceRect) -> usize {
    let Some(st) = state_lock().try_lock() else {
        return 0;
    };
    if index >= st.mgr.live_count {
        return 0;
    }
    let p = st.mgr.live[index];
    *rect_out = p.rect;
    let kb = p.key.as_bytes();
    let n = kb.len().min(key_out.len());
    key_out[..n].copy_from_slice(&kb[..n]);
    let _ = is_valid_panel_rect(p.rect);
    n
}
