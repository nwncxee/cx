//! FFI exports for the CX area map & minimap (`cx_core::map_core` + `cx_host::services::map`).

use alloc::boxed::Box;
use core::mem::size_of;

use cx_core::services::map::{
    AnimStyle, EdgeIndicator, ExploreAnimator, MinimapMargins, MinimapPillLayout, MinimapView,
    MinimapViewInput, TileUvs, TileVisual, TrailPoint, TrailRing, WaveRing, minimap_area_view,
    minimap_outer_margins, minimap_pill_layout, project_edge_indicator, tile_uvs,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::world::map::{self, MapCallbacks};

use crate::bytes_from_raw;
use crate::host::services::with_ffi_host_ctx;

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

// ---- ExploreAnimator ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_map_anim_new() -> *mut ExploreAnimator {
    Box::into_raw(Box::new(ExploreAnimator::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_anim_free(ptr: *mut ExploreAnimator) {
    if !ptr.is_null() {
        unsafe { drop(Box::from_raw(ptr)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_anim_reset(ptr: *mut ExploreAnimator) {
    if let Some(a) = unsafe { ptr.as_mut() } {
        a.reset();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_anim_sync(
    ptr: *mut ExploreAnimator,
    area_id: u32,
    width: u32,
    height: u32,
    bits_ptr: *const u8,
    bits_len: usize,
    player_wx: f32,
    player_wy: f32,
    now_sec: f64,
    style: u8,
) -> u32 {
    let Some(a) = (unsafe { ptr.as_mut() }) else {
        return 0;
    };
    let bits = unsafe { bytes_from_raw(bits_ptr, bits_len) };
    a.sync(
        area_id,
        width as usize,
        height as usize,
        bits,
        player_wx,
        player_wy,
        now_sec,
        AnimStyle::from_u8(style),
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_anim_sample(
    ptr: *mut ExploreAnimator,
    now_sec: f64,
    style: u8,
    out_tiles: *mut TileVisual,
    tiles_len: usize,
    out_rings: *mut WaveRing,
    rings_len: usize,
    out_ring_count: *mut u32,
) -> u32 {
    let Some(a) = (unsafe { ptr.as_mut() }) else {
        return 0;
    };
    let Some(tiles) = (unsafe { slice_from_raw_mut(out_tiles, tiles_len) }) else {
        return 0;
    };
    let Some(rings) = (unsafe { slice_from_raw_mut(out_rings, rings_len) }) else {
        return 0;
    };
    let (active, ring_n) = a.sample(now_sec, AnimStyle::from_u8(style), tiles, rings);
    if !out_ring_count.is_null() && out_ring_count.is_aligned() {
        unsafe { *out_ring_count = ring_n as u32 };
    }
    active as u32
}

// ---- TrailRing ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_map_trail_new() -> *mut TrailRing {
    Box::into_raw(Box::new(TrailRing::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_trail_free(ptr: *mut TrailRing) {
    if !ptr.is_null() {
        unsafe { drop(Box::from_raw(ptr)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_trail_clear(ptr: *mut TrailRing) {
    if let Some(t) = unsafe { ptr.as_mut() } {
        t.clear();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_trail_push(
    ptr: *mut TrailRing,
    area_id: u32,
    wx: f32,
    wy: f32,
    min_step_m: f32,
) {
    if let Some(t) = unsafe { ptr.as_mut() } {
        t.push(area_id, wx, wy, min_step_m);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_trail_copy(
    ptr: *const TrailRing,
    out_pts: *mut TrailPoint,
    out_len: usize,
) -> u32 {
    let Some(t) = (unsafe { ptr.as_ref() }) else {
        return 0;
    };
    let Some(out) = (unsafe { slice_from_raw_mut(out_pts, out_len) }) else {
        return 0;
    };
    t.copy_out(out) as u32
}

// ---- Pure geometry helpers ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_tile_uvs(orientation: u8, out_uvs: *mut TileUvs) {
    if !out_uvs.is_null() && out_uvs.is_aligned() {
        unsafe { *out_uvs = tile_uvs(orientation) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_edge_indicator(
    sx: f32,
    sy: f32,
    cx: f32,
    cy: f32,
    half_w: f32,
    half_h: f32,
    is_circle: u8,
    inset: f32,
    out_ind: *mut EdgeIndicator,
) {
    if !out_ind.is_null() && out_ind.is_aligned() {
        unsafe {
            *out_ind = project_edge_indicator(
                sx,
                sy,
                cx,
                cy,
                half_w,
                half_h,
                is_circle != 0,
                inset,
            );
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_minimap_margins(
    size: f32,
    scale: f32,
    is_circle: u8,
    label_above: u8,
    rotate: u8,
    out_margins: *mut MinimapMargins,
) {
    if !out_margins.is_null() && out_margins.is_aligned() {
        unsafe {
            *out_margins = minimap_outer_margins(
                size,
                scale,
                is_circle != 0,
                label_above != 0,
                rotate != 0,
            );
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_minimap_pill_layout(
    px0: f32,
    px1: f32,
    scale: f32,
    grip_in_pill: u8,
    grip_left: u8,
    name_w: f32,
    right_w: f32,
    out_layout: *mut MinimapPillLayout,
) {
    if !out_layout.is_null() && out_layout.is_aligned() {
        unsafe {
            *out_layout = minimap_pill_layout(
                px0,
                px1,
                scale,
                grip_in_pill != 0,
                grip_left != 0,
                name_w,
                right_w,
            );
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_minimap_area_view(
    input: *const MinimapViewInput,
    out_view: *mut MinimapView,
) {
    if input.is_null() || !input.is_aligned() || out_view.is_null() || !out_view.is_aligned() {
        return;
    }
    unsafe { *out_view = minimap_area_view(&*input) };
}

// ---- Host hooks & engine senders ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_hooks_attach(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cbs: MapCallbacks,
) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| map::attach(ctx, cbs)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_map_close_stock_if_open(gui: isize) {
    map::close_stock_map_if_open(gui);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_map_notify_gui_event(
    gui: isize,
    event_type: i32,
    integer: i32,
    oid: u32,
) -> u8 {
    u8::from(map::notify_gui_event(gui, event_type, integer, oid))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_send_pin_add(
    x: f32,
    y: f32,
    z: f32,
    raw_ptr: *const u8,
    raw_len: usize,
) -> u8 {
    let raw = unsafe { bytes_from_raw(raw_ptr, raw_len) };
    u8::from(map::send_pin_add(x, y, z, raw))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_send_pin_change(
    x: f32,
    y: f32,
    z: f32,
    raw_ptr: *const u8,
    raw_len: usize,
    pin_id: u32,
) -> u8 {
    let raw = unsafe { bytes_from_raw(raw_ptr, raw_len) };
    u8::from(map::send_pin_change(x, y, z, raw, pin_id))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_map_send_pin_remove(pin_id: u32) -> u8 {
    u8::from(map::send_pin_remove(pin_id))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_map_local_update_pin(
    pin_id: u32,
    x: f32,
    y: f32,
    z: f32,
    raw_ptr: *const u8,
    raw_len: usize,
) -> u8 {
    let raw = unsafe { bytes_from_raw(raw_ptr, raw_len) };
    u8::from(map::local_update_pin(pin_id, x, y, z, raw))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_map_local_remove_pin(area_ptr: isize, pin_id: u32) -> u8 {
    u8::from(map::local_remove_pin(area_ptr, pin_id))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_map_can_dm_jump() -> u8 {
    u8::from(map::can_dm_jump())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_map_send_dm_goto(
    area_id: u32,
    x: f32,
    y: f32,
    z: f32,
    all_players: u8,
) -> u8 {
    u8::from(map::send_dm_goto(area_id, x, y, z, all_players != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_map_walk_to_point(x: f32, y: f32, z: f32) -> u8 {
    u8::from(map::walk_to_point(x, y, z))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anim_and_trail_ffi_lifecycle_is_miri_clean() {
        let a = cxrs_map_anim_new();
        assert!(!a.is_null());
        let bits0 = [0u8; 16];
        let bits1 = [1u8; 16];
        unsafe {
            assert_eq!(cxrs_map_anim_sync(a, 10, 4, 4, bits0.as_ptr(), 16, 10.0, 10.0, 1.0, 2), 0);
            assert_eq!(cxrs_map_anim_sync(a, 10, 4, 4, bits1.as_ptr(), 16, 10.0, 10.0, 2.0, 2), 16);
            let mut vis = [TileVisual::default(); 16];
            let mut rings = [WaveRing::default(); 4];
            let mut rn = 0u32;
            let active = cxrs_map_anim_sample(a, 2.15, 2, vis.as_mut_ptr(), 16, rings.as_mut_ptr(), 4, &raw mut rn);
            assert!(active > 0);
            assert_eq!(rn, 1);
            cxrs_map_anim_reset(a);
            cxrs_map_anim_free(a);
        }

        let tr = cxrs_map_trail_new();
        assert!(!tr.is_null());
        unsafe {
            cxrs_map_trail_push(tr, 10, 5.0, 5.0, 2.5);
            cxrs_map_trail_push(tr, 10, 12.0, 5.0, 2.5);
            let mut pts = [TrailPoint::default(); 8];
            assert_eq!(cxrs_map_trail_copy(tr, pts.as_mut_ptr(), 8), 2);
            cxrs_map_trail_clear(tr);
            cxrs_map_trail_free(tr);
        }

        let mut uv = TileUvs { u0: 0.0, v0: 0.0, u1: 0.0, v1: 0.0, u2: 0.0, v2: 0.0, u3: 0.0, v3: 0.0 };
        unsafe { cxrs_map_tile_uvs(1, &raw mut uv) };
        assert_eq!((uv.u0, uv.v0), (1.0, 1.0));

        let mut ind = EdgeIndicator::default();
        unsafe { cxrs_map_edge_indicator(200.0, 100.0, 100.0, 100.0, 50.0, 50.0, 1, 5.0, &raw mut ind) };
        assert_eq!(ind.clamped, 1);
        assert!((ind.x - 145.0).abs() < 1e-3);

        let mut margins = MinimapMargins::default();
        unsafe { cxrs_map_minimap_margins(210.0, 1.0, 1, 0, 0, &raw mut margins) };
        assert_eq!(margins, MinimapMargins { left: 8.0, top: 6.0, right: 8.0, bottom: 0.0 });

        let mut pill = MinimapPillLayout::default();
        unsafe { cxrs_map_minimap_pill_layout(4.0, 206.0, 1.0, 0, 1, 100.0, 0.0, &raw mut pill) };
        assert_eq!(pill.draw_name, 1);
        assert_eq!(pill.draw_right, 0);
        assert!((pill.name_x - 55.0).abs() < 1e-3);

        let input = MinimapViewInput {
            player_wx: 3.0,
            player_wy: 80.0,
            area_w: 320.0,
            area_h: 160.0,
            half_w: 100.0,
            half_h: 100.0,
            inset: 10.0,
            px_per_meter: 2.0,
            max_px_per_meter: 8.0,
            ..MinimapViewInput::default()
        };
        let mut view = MinimapView::default();
        unsafe { cxrs_map_minimap_area_view(&raw const input, &raw mut view) };
        assert_eq!(view, MinimapView { center_wx: 45.0, center_wy: 80.0, px_per_meter: 2.0 });
    }
}
