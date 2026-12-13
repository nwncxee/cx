#![cfg_attr(not(any(test, debug_assertions)), no_std)]

extern crate alloc;

pub mod anim_p13;
pub mod anim_runs;
pub mod atlas_shelf;
pub mod bake_cache;
pub mod camera_vertical_p12;
pub mod content_pool;
pub mod cores_p11;
pub mod db_table;
pub mod dds;
pub mod dirty_spans;
pub mod draw_recipe;
pub mod emitter_pool;
pub mod fluid_water;
pub mod gff;
pub mod hit_grid;
pub mod hook_points;
pub mod host;
pub mod knobs_zones_p12;
pub mod lightmap_pack;
pub mod map;
pub mod mdl_binary;
pub mod mesh_arena;
pub mod mesh_bvh;
pub mod model_cache;
pub mod nui_cold_p13;
pub mod nui_hot_p13;
pub mod perf_nui_p12;
pub mod plt;
pub mod policy;
pub mod rhi_cmd;
pub mod rhi_core;
pub mod services;
pub mod services_p11;
pub mod simplify;
pub mod sound_p13;
pub mod spellbook;
pub mod sshsig;
pub mod tex_budget;
pub mod tex_pipeline;
pub mod tex_table;
pub mod tga;
pub mod ui_p12;
pub mod uniform_grid;
pub mod var_font;
pub mod vk_state;
pub mod vram_ladder;
pub mod workshop;
pub mod chat_p14;
pub mod inventory_p14;
pub mod overlays_p14;
pub mod radial_quickbar_p14;
pub mod service_tails_p14;
pub mod knob_panel_p15;
pub mod service_closure_p15;
pub mod ui_chrome_p15;
pub mod ui_fonts_p15;
pub mod ui_host_p15;
pub mod ui_widgets_p15;
pub mod graphics_infra_p16;
pub mod null_gl_p16;
pub mod vk_glsl_p16;
pub mod vk_backend_p16;
pub mod alloy_assets_p17;
pub mod alloy_core_p17;
pub mod alloy_sims_p17;
pub mod alloy_seam_p17;
pub mod alloy_db_p17;
pub mod perf_engine;

#[cfg(not(any(test, debug_assertions)))]
mod runtime {
    use core::alloc::{GlobalAlloc, Layout};
    use core::panic::PanicInfo;

    #[cfg_attr(target_os = "linux", link(name = "c"))]
    unsafe extern "C" {
        fn malloc(size: usize) -> *mut u8;
        fn free(ptr: *mut u8);
        fn abort() -> !;
    }

    #[cfg(target_os = "linux")]
    #[unsafe(no_mangle)]
    pub extern "C" fn rust_eh_personality() {}

    /// Minimal allocator over the host C runtime (`glibc` on Linux, static UCRT `/MT` on Windows).
    /// Over-aligns with a pointer header when `layout.align() > 16`.
    struct CAllocator;

    unsafe impl GlobalAlloc for CAllocator {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            let align = layout.align();
            let size = layout.size().max(1);
            if align <= 16 {
                return unsafe { malloc(size) };
            }
            let total = match size
                .checked_add(align)
                .and_then(|n| n.checked_add(core::mem::size_of::<usize>()))
            {
                Some(n) => n,
                None => return core::ptr::null_mut(),
            };
            let raw = unsafe { malloc(total) };
            if raw.is_null() {
                return core::ptr::null_mut();
            }
            let start = (raw as usize) + core::mem::size_of::<usize>();
            let aligned = (start + align - 1) & !(align - 1);
            unsafe {
                *((aligned - core::mem::size_of::<usize>()) as *mut *mut u8) = raw;
            }
            aligned as *mut u8
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            if ptr.is_null() {
                return;
            }
            if layout.align() <= 16 {
                unsafe { free(ptr) };
                return;
            }
            let raw = unsafe { *((ptr as usize - core::mem::size_of::<usize>()) as *const *mut u8) };
            unsafe { free(raw) };
        }
    }

    #[global_allocator]
    static ALLOC: CAllocator = CAllocator;

    #[panic_handler]
    fn panic(_info: &PanicInfo) -> ! {
        unsafe { abort() }
    }
}

/// Convert a C `(ptr, len)` pair into a byte slice, mapping `len == 0` to `&[]` even if `ptr` is null
/// (C# `fixed (byte* p = ReadOnlySpan<byte>.Empty)` passes a null pointer).
///
/// # Safety
/// When `len > 0`, `ptr` must be non-null and valid for reads of `len` bytes for `'a`.
#[inline]
pub(crate) unsafe fn bytes_from_raw<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 || ptr.is_null() {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(ptr, len) }
    }
}

/// Convert a C `(ptr, len)` pair into a mutable byte slice, mapping `len == 0` to `&mut []`.
///
/// # Safety
/// When `len > 0`, `ptr` must be non-null, unaliased, and valid for reads and writes of `len` bytes for `'a`.
#[inline]
pub(crate) unsafe fn bytes_from_raw_mut<'a>(ptr: *mut u8, len: usize) -> &'a mut [u8] {
    if len == 0 || ptr.is_null() {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(ptr, len) }
    }
}

/// True iff byte ranges `[a_ptr, a_ptr + a_bytes)` and `[b_ptr, b_ptr + b_bytes)` do not overlap.
/// Empty ranges (`a_bytes == 0 || b_bytes == 0`) are always disjoint.
/// Prevents LLVM `noalias` / Rust `&mut` aliasing UB across raw FFI slice boundaries.
#[inline]
pub(crate) fn ranges_disjoint<A, B>(
    a_ptr: *const A,
    a_elems: usize,
    b_ptr: *const B,
    b_elems: usize,
) -> bool {
    if a_elems == 0 || b_elems == 0 || a_ptr.is_null() || b_ptr.is_null() {
        return true;
    }
    let Some(a_bytes) = a_elems.checked_mul(core::mem::size_of::<A>()) else {
        return false;
    };
    let Some(b_bytes) = b_elems.checked_mul(core::mem::size_of::<B>()) else {
        return false;
    };
    if a_bytes == 0 || b_bytes == 0 {
        return true;
    }
    let a_start = a_ptr.addr();
    let b_start = b_ptr.addr();
    let Some(a_end) = a_start.checked_add(a_bytes) else {
        return false;
    };
    let Some(b_end) = b_start.checked_add(b_bytes) else {
        return false;
    };
    a_end <= b_start || b_end <= a_start
}

#[cfg(test)]
pub(crate) mod test_util {
    /// 16-byte-aligned backing buffer for testing FFI alignment guards deterministically under Miri.
    ///
    /// Never manufacture an unaligned pointer from `[0u8; N].as_ptr().add(1)`: `[u8; N]` has
    /// alignment 1, so under Miri's stack randomization `base + 1` can land on a 4- or 8-byte
    /// boundary and silently pass `ptr.is_aligned()`.
    #[repr(align(16))]
    pub(crate) struct MisalignedBuf<const N: usize>([u8; N]);

    impl<const N: usize> MisalignedBuf<N> {
        pub(crate) const fn zeroed() -> Self {
            Self([0u8; N])
        }

        /// Returns a pointer offset by +1 byte from the 16-byte-aligned base, guaranteed in-bounds
        /// for `size_of::<T>()` bytes and misaligned for any `T` with `align_of::<T>() > 1`.
        pub(crate) fn ptr<T>(&self) -> *const T {
            assert!(
                core::mem::align_of::<T>() > 1,
                "type has alignment 1 and cannot be misaligned"
            );
            assert!(
                N > core::mem::size_of::<T>(),
                "backing buffer too small for +1 byte offset"
            );
            let p = unsafe { self.0.as_ptr().add(1).cast::<T>() };
            assert!(!p.is_aligned());
            p
        }

        /// Mutable counterpart of [`Self::ptr`].
        pub(crate) fn mut_ptr<T>(&mut self) -> *mut T {
            assert!(
                core::mem::align_of::<T>() > 1,
                "type has alignment 1 and cannot be misaligned"
            );
            assert!(
                N > core::mem::size_of::<T>(),
                "backing buffer too small for +1 byte offset"
            );
            let p = unsafe { self.0.as_mut_ptr().add(1).cast::<T>() };
            assert!(!p.is_aligned());
            p
        }
    }

    #[test]
    fn misaligned_buf_guarantees_unaligned_pointers() {
        let mut buf = MisalignedBuf::<32>::zeroed();
        assert!(!buf.ptr::<u16>().is_aligned());
        assert!(!buf.ptr::<i32>().is_aligned());
        assert!(!buf.ptr::<u64>().is_aligned());
        assert!(!buf.ptr::<u128>().is_aligned());
        assert!(!buf.mut_ptr::<i32>().is_aligned());
        assert!(!buf.mut_ptr::<u64>().is_aligned());
    }
}
