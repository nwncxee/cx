//! Pure-Rust per-frame draw-path histogram (`managed/Services/Perf/DrawStatsService.cs`).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::perf::cores::{DRAW_STATS_PRIORITY, DrawStatsCore};

use crate::engine::engine_gen::views::{VdoElemItem, VertexDataObject};
use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::service::HostContext;
use crate::services::{read_slot, read_trampoline};
use crate::platform::sync::{LazyGlobal, SpinMutex};

const PHASE_POST_PRESENT: usize = 2;

static ENABLED: AtomicBool = AtomicBool::new(false);
static BUCKET: AtomicI32 = AtomicI32::new(-1);
static DRAW_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static BUCKET_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CORE: LazyGlobal<SpinMutex<DrawStatsCore>> = LazyGlobal::new();

#[inline]
fn core_lock() -> &'static SpinMutex<DrawStatsCore> {
    CORE.get_or_init(|| SpinMutex::new(DrawStatsCore::new()))
}

#[inline]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

pub fn init(ctx: &mut HostContext<'_>, arm: bool) -> bool {
    let _ = ctx.frames.register_native(
        PHASE_POST_PRESENT,
        0,
        on_end_frame_tick,
        0,
        "DrawStatsService.endFrame",
    );
    if !arm {
        ENABLED.store(false, Ordering::Release);
        return false;
    }
    let _ = core_lock();
    let slot = ctx.hooks.chain_sym(
        SymId::GlRenderVertexData,
        on_vdo_draw as *const () as usize as isize,
        DRAW_STATS_PRIORITY,
    );
    DRAW_SLOT.store(slot.cast::<c_void>(), Ordering::Release);
    let orig = ctx.hooks.install_sym(
        SymId::RenderDrawBucket,
        on_bucket as *const () as usize as isize,
    );
    BUCKET_ORIG.store(core::ptr::with_exposed_provenance_mut(orig as usize), Ordering::Release);

    let ok = !slot.is_null();
    ENABLED.store(ok, Ordering::Release);
    ctx.log.info(if ok {
        "DrawStatsService: draw-path histogram armed ([drawstats] every 900 frames)"
    } else {
        "DrawStatsService: RenderVertexData unresolved -- stats unavailable"
    });
    ok
}

unsafe extern "C" fn on_bucket(scene: isize, id: i32) {
    let prev = BUCKET.swap(id, Ordering::AcqRel);
    if let Some(orig) = unsafe { read_trampoline::<fns::RenderDrawBucketFn>(&BUCKET_ORIG) } {
        unsafe { orig(scene, id) };
    }
    BUCKET.store(prev, Ordering::Release);
}

unsafe extern "C" fn on_vdo_draw(vdo: isize, item: u32, prim: u32, size: u32, offset: u32) {
    if let Some(next) = unsafe { read_slot::<fns::GlRenderVertexDataFn>(&DRAW_SLOT) } {
        unsafe { next(vdo, item, prim, size, offset) };
    }
    if !enabled() || vdo == 0 {
        return;
    }
    let in_bucket = BUCKET.load(Ordering::Acquire) >= 0;
    let v = VertexDataObject::new(vdo);
    let is_indexed = unsafe { v.mode() } == 1;
    let idx_count = if !is_indexed {
        0
    } else if size != u32::MAX {
        size as i32
    } else {
        let items = unsafe { v.elem_items() };
        if items != 0 {
            unsafe { VdoElemItem::new(items).at(item as isize).count() }
        } else {
            0
        }
    };
    core_lock()
        .lock()
        .observe(vdo as usize, item, in_bucket, is_indexed, idx_count);
}

unsafe extern "C" fn on_end_frame_tick(_ctx: usize) {
    end_frame();
}

pub fn end_frame() {
    if !enabled() {
        return;
    }
    let Some(rep) = core_lock().lock().end_frame() else {
        return;
    };
    let f = rep.frames as f32;
    let draws = rep.draws as f32;
    let idx_denom = if rep.indexed > 0 { rep.indexed as f32 } else { 1.0 };
    let over = if rep.g_over + rep.p_over > 0 {
        format!(", hash-over {}/{}", rep.g_over, rep.p_over)
    } else {
        alloc::string::String::new()
    };
    crate::runtime::log::global_info(&format!(
        "DrawStatsService: [drawstats] {:.0} draws/frame ({:.0}% indexed, {:.0}% in-bucket, avg {:.0} idx), {} vdo groups{}",
        draws / f,
        100.0 * (rep.indexed as f32) / draws,
        100.0 * (rep.bucket_draws as f32) / draws,
        (rep.idx_sum as f32) / idx_denom,
        rep.group_count,
        over,
    ));
    for i in 0..rep.top_len {
        let e = rep.top[i];
        crate::runtime::log::global_info(&format!(
            "DrawStatsService: [drawstats]   vdo=0x{:x}: {:.1} draws/frame, {} items, avg {:.0} idx",
            e.vdo,
            (e.draws as f32) / f,
            e.items,
            (e.idx_sum as f32) / (e.draws as f32),
        ));
    }
}
