use alloc::boxed::Box;
use cx_core::alloy::pass::lightmap_pack::{
    CLASS_BASE, CLASS_FINE, GUTTER, LitSurface, MAX_AREA_HALVE, MAX_PAGES, PAGE_SIZE, PlaceOutcome,
    ShelfPacker, cell, halves, lightmap_pool_alloc_layers, pool_limit, pool_pages, walk_texels,
};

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

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_walk_texels(surfaces: *const LitSurface, n: usize, near: f32, baseline: i32) -> i64 {
    if surfaces.is_null() || !surfaces.is_aligned() || n > isize::MAX as usize / size_of::<LitSurface>() {
        return 0;
    }
    walk_texels(unsafe { core::slice::from_raw_parts(surfaces, n) }, near, baseline)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_lm_packer_new() -> *mut ShelfPacker {
    Box::into_raw(Box::new(ShelfPacker::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_packer_free(p: *mut ShelfPacker) {
    if !p.is_null() {
        unsafe {
            drop(Box::from_raw(p));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_packer_clear(p: *mut ShelfPacker) {
    if !p.is_null() {
        unsafe {
            (*p).clear();
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_packer_place(
    p: *mut ShelfPacker,
    w: i32,
    h: i32,
    cls: u8,
    layers: i32,
    out: *mut PlaceOutcome,
) {
    let res = if p.is_null()
        || (cls != CLASS_BASE && cls != CLASS_FINE)
        || layers <= 0
        || w < 0
        || h < 0
        || w > PAGE_SIZE - 2 * GUTTER
        || h > PAGE_SIZE - 2 * GUTTER
    {
        PlaceOutcome {
            placed: 0,
            page: -1,
            x: 0,
            y: 0,
        }
    } else {
        let clamped_layers = if layers > MAX_PAGES as i32 {
            MAX_PAGES as i32
        } else {
            layers
        };
        unsafe { (*p).place(w, h, cls, clamped_layers) }
    };
    if !out.is_null() {
        unsafe {
            *out = res;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_packer_evict_page(p: *mut ShelfPacker, page: i32) {
    if !p.is_null() && page >= 0 && page < MAX_PAGES as i32 {
        unsafe {
            (*p).evict_page(page);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_packer_pages_used(p: *const ShelfPacker) -> i32 {
    if p.is_null() {
        return 0;
    }
    unsafe { (*p).pages_used() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_packer_page_class(p: *const ShelfPacker, page: i32) -> u8 {
    if p.is_null() || page < 0 || page >= MAX_PAGES as i32 {
        return 0;
    }
    unsafe { (*p).page_class[page as usize] }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_packer_pack_page(p: *const ShelfPacker) -> i32 {
    if p.is_null() {
        return 0;
    }
    unsafe { (*p).pack_page }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_packer_snapshot(p: *const ShelfPacker, out: *mut ShelfPacker) {
    if !p.is_null() && !out.is_null() {
        unsafe {
            *out = *p;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_lm_packer_restore(
    p: *mut ShelfPacker,
    src: *const ShelfPacker,
) -> i32 {
    if p.is_null() || src.is_null() {
        return 0;
    }
    if unsafe { (*p).restore_checked(&*src) } {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_lightmap_packer_lifecycle_and_null_safe() {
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

            let p = cxrs_lm_packer_new();
            let mut out = PlaceOutcome {
                placed: 0,
                page: -1,
                x: 0,
                y: 0,
            };
            cxrs_lm_packer_place(p, 100, 50, CLASS_BASE, 2, &mut out);
            assert_eq!((out.placed, out.page, out.x, out.y), (1, 0, 2, 2));
            cxrs_lm_packer_place(p, 100, 50, CLASS_FINE, 2, &mut out);
            assert_eq!((out.placed, out.page, out.x, out.y), (1, 1, 2, 2));
            assert_eq!(cxrs_lm_packer_pages_used(p), 2);

            let mut snap = ShelfPacker::new();
            cxrs_lm_packer_snapshot(p, &mut snap);
            cxrs_lm_packer_evict_page(p, 1);
            assert_eq!(cxrs_lm_packer_pages_used(p), 1);
            assert_eq!(cxrs_lm_packer_restore(p, &snap), 1);
            assert_eq!(cxrs_lm_packer_pages_used(p), 2);

            // Corrupt snapshot rejected safely.
            snap.shelf_x[0] = 3; // not block-aligned
            assert_eq!(cxrs_lm_packer_restore(p, &snap), 0);
            cxrs_lm_packer_free(p);
        }
    }
}
