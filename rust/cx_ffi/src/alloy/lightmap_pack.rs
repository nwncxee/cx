use alloc::boxed::Box;
use cx_core::alloy::pass::lightmap_pack::{
    GUTTER, LitSurface, MAX_AREA_HALVE, MAX_PAGES, PAGE_SIZE, cell, halves, lightmap_pool_alloc_layers, pool_limit, pool_pages,
    walk_texels,
};
use cx_core::alloy::pass::lightmap_rows::{HeldRect, LightmapPages, PlaceOutcome, Reach, kept_texels, new_row_packer};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_lm_cell(n: i32) -> i32 {
    if n < 0 {
        return 0;
    }
    if n > PAGE_SIZE - 2 * GUTTER {
        return (n.saturating_add(2 * GUTTER + 3)) & !3;
    }
    cell(n)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_lm_pool_pages(vram_mib: i32, total_mib: i64, free_mib: i64, own_mib: i64) -> i32 {
    pool_pages(vram_mib, total_mib, free_mib, own_mib)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_lm_pool_limit(pages: i32, held: i32, used: i32) -> i32 {
    pool_limit(pages, held, used)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_lm_pool_alloc_layers(need: u32, held: u32, cap: u32, exact: u8) -> u32 {
    lightmap_pool_alloc_layers(need, held, cap, exact != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_lm_halves(placed: i64, demand: i64, cap: i64, area_halve: i32) -> i32 {
    let p = if placed < 0 { 0 } else { placed };
    let d = if demand < 0 { 0 } else { demand };
    let ah = if area_halve < 0 {
        0
    } else if area_halve > MAX_AREA_HALVE {
        MAX_AREA_HALVE
    } else {
        area_halve
    };
    halves(p, d, cap, ah)
}

/// The `n` values at `p`: none when that is no such array.
unsafe fn array<'a, T>(p: *const T, n: usize) -> &'a [T] {
    if p.is_null() || !p.is_aligned() || n > isize::MAX as usize / size_of::<T>() {
        return &[];
    }
    unsafe { core::slice::from_raw_parts(p, n) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_walk_texels(surfaces: *const LitSurface, n: usize, near: f32, baseline: i32) -> i64 {
    walk_texels(unsafe { array(surfaces, n) }, near, baseline)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_kept_texels(held: *const HeldRect, n: usize, reach: *const Reach) -> i64 {
    match unsafe { reach.as_ref() } {
        Some(reach) => kept_texels(unsafe { array(held, n) }, reach),
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_lm_pages_new() -> *mut LightmapPages {
    Box::into_raw(Box::default())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_pages_free(p: *mut LightmapPages) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_pages_clear(p: *mut LightmapPages) {
    if let Some(p) = unsafe { p.as_mut() } {
        *p.rows() = new_row_packer();
        p.pass();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_pages_pass(p: *mut LightmapPages) {
    if let Some(p) = unsafe { p.as_mut() } {
        p.pass();
    }
}

/// Is a rect of so many texels a side one that fits a page?
fn fits(w: i32, h: i32) -> bool {
    let side = 0..=PAGE_SIZE - 2 * GUTTER;
    side.contains(&w) && side.contains(&h)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_pages_place(p: *mut LightmapPages, w: i32, h: i32, kind: u8, pages: i32, out: *mut PlaceOutcome) {
    let placed = match unsafe { p.as_mut() } {
        Some(p) if fits(w, h) => p.rows().place(w, h, kind, pages.min(MAX_PAGES as i32)),
        _ => PlaceOutcome { placed: 0, page: -1, x: 0, y: 0 },
    };
    if let Some(out) = unsafe { out.as_mut() } {
        *out = placed;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_pages_refuses(p: *const LightmapPages, w: i32, h: i32, ask: i32) -> u8 {
    match unsafe { p.as_ref() } {
        Some(p) if fits(w, h) => u8::from(p.refuses(w, h, ask)),
        _ => 1,
    }
}

/// Opens rows for a rect (`LightmapPages::open`): how many of the `n` rects at `held` had a part of them, whose places there are
/// written to `gone`, which has room for all; -1 when there are none for it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_pages_open(
    p: *mut LightmapPages,
    held: *const HeldRect,
    n: usize,
    reach: *const Reach,
    w: i32,
    h: i32,
    ask: i32,
    pages: i32,
    gone: *mut i32,
) -> i32 {
    let (Some(p), Some(reach)) = (unsafe { p.as_mut() }, unsafe { reach.as_ref() }) else { return -1 };
    let held = unsafe { array(held, n) };
    if !fits(w, h) || held.len() != n || gone.is_null() || !gone.is_aligned() {
        return -1;
    }
    let gone = unsafe { core::slice::from_raw_parts_mut(gone, n) };
    p.open(held, reach, w, h, ask, pages, gone).map_or(-1, |n| n as i32)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_pages_hold(p: *mut LightmapPages, page: i32) {
    if let Some(p) = unsafe { p.as_mut() } {
        p.rows().hold(page);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_pages_forget(p: *mut LightmapPages, page: i32) {
    if let Some(p) = unsafe { p.as_mut() } {
        p.rows().forget(page);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_pages_used(p: *mut LightmapPages) -> i32 {
    unsafe { p.as_mut() }.map_or(0, |p| p.rows().pages_used())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::pass::lightmap_rows::{ASK_BASE, ASK_FAR, KIND_BASE, KIND_FINE, USE_READ};

    #[test]
    fn ffi_lightmap_budget_and_walk_are_null_safe() {
        unsafe {
            assert_eq!(cxrs_lm_cell(100), 104);
            assert_eq!(cxrs_lm_pool_pages(480, 8192, -1, 0), 10);
            assert_eq!(cxrs_lm_pool_limit(1, 4, 3), 4);
            assert_eq!(cxrs_lm_pool_alloc_layers(0, 0, 10, 0), 0);
            assert_eq!(cxrs_lm_pool_alloc_layers(1, 0, 10, 0), 2);
            assert_eq!(cxrs_lm_pool_alloc_layers(3, 0, 10, 1), 3);
            assert_eq!(cxrs_lm_halves(100, 12, 107, 0), 1);
            let one = [LitSurface { x: 0.0, y: 0.0, w: 100, h: 50, tier: 1 }];
            assert_eq!(cxrs_lm_walk_texels(one.as_ptr(), 1, 40.0, 1), 104 * 56 + 2 * 204 * 104);
            assert_eq!(cxrs_lm_walk_texels(core::ptr::null(), 1, 40.0, 1), 0);
            assert_eq!(cxrs_lm_kept_texels(core::ptr::null(), 1, core::ptr::null()), 0);
        }
    }

    #[test]
    fn ffi_lightmap_pages_lifecycle_and_null_safe() {
        let reach = Reach { player: [0.0; 3], window: [0.0; 3], keep: 0.0, near: 40.0, baseline: 2 };
        let mut gone = [-1; 1];
        let mut out = PlaceOutcome { placed: 0, page: -1, x: 0, y: 0 };
        unsafe {
            let p = cxrs_lm_pages_new();
            cxrs_lm_pages_place(p, 4000, 50, KIND_BASE, 1, &mut out);
            assert_eq!(out.placed, 0, "no rows are open yet");
            assert_eq!(cxrs_lm_pages_open(p, core::ptr::null(), 1, &reach, 4000, 50, ASK_BASE, 1, gone.as_mut_ptr()), -1);
            assert_eq!(cxrs_lm_pages_open(p, core::ptr::dangling(), 0, &reach, 4000, 50, ASK_BASE, 1, gone.as_mut_ptr()), 0);
            cxrs_lm_pages_place(p, 4000, 50, KIND_BASE, 1, &mut out);
            assert_eq!((out.placed, out.page, out.x, out.y), (1, 0, 2, 2));
            assert_eq!(cxrs_lm_pages_used(p), 1);

            // A page the baseline has all of makes no room for detail, and the pass remembers that.
            let held = HeldRect { page: 0, x: 0, y: 0, w: 4096, h: 4096, tier: 2, used: USE_READ, at: [0.0; 3], r: 1.0 };
            assert_eq!(cxrs_lm_pages_refuses(p, 4000, 50, ASK_FAR), 0);
            assert_eq!(cxrs_lm_pages_open(p, &held, 1, &reach, 4000, 50, ASK_FAR, 1, gone.as_mut_ptr()), -1);
            assert_eq!(cxrs_lm_pages_refuses(p, 4000, 50, ASK_FAR), 1);
            assert_eq!(cxrs_lm_pages_open(p, &held, 1, &reach, 4000, 50, ASK_FAR, 2, gone.as_mut_ptr()), -1);
            cxrs_lm_pages_pass(p);
            assert_eq!(cxrs_lm_pages_open(p, &held, 1, &reach, 4000, 50, ASK_FAR, 2, gone.as_mut_ptr()), 0);
            cxrs_lm_pages_place(p, 4000, 50, KIND_FINE, 2, &mut out);
            assert_eq!((out.placed, out.page), (1, 1));
            assert_eq!(cxrs_lm_kept_texels(&held, 1, &reach), 4096 * 4096);

            cxrs_lm_pages_forget(p, 1);
            assert_eq!(cxrs_lm_pages_used(p), 1);
            cxrs_lm_pages_hold(p, 3);
            assert_eq!(cxrs_lm_pages_used(p), 4);
            cxrs_lm_pages_place(p, -1, 50, KIND_FINE, 2, &mut out);
            assert_eq!(out.placed, 0, "a side below zero is no rect");
            cxrs_lm_pages_clear(p);
            assert_eq!(cxrs_lm_pages_used(p), 0);
            cxrs_lm_pages_free(p);
            cxrs_lm_pages_free(core::ptr::null_mut());
            assert_eq!(cxrs_lm_pages_used(core::ptr::null_mut()), 0);
        }
    }
}
