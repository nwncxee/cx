//! Pure-Rust engine per-frame scene-walk bypass (`ManageSceneBSP` & `AddPartsToDrawBuckets`,
//! `managed/Services/Perf/SceneWalkService.cs`).

use alloc::format;
use alloc::string::String;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicPtr, Ordering};

use cx_core::perf::cores::{
    BUCKETS_EVERY, ZONE_BSP, ZONE_BUCKETS, decide_scene_walk, should_thin_buckets,
};

use crate::engine::engine_gen::views::Scene;
use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::frame_zones;
use crate::runtime::service::HostContext;
use crate::services::read_trampoline;

#[repr(C)]
struct ExoArrayRec {
    items: isize,
    count: i32,
    alloc: i32,
}

static ALLOY_ACTIVE: AtomicBool = AtomicBool::new(false);
static SKIP_BSP: AtomicBool = AtomicBool::new(false);
static SKIP_BUCKETS: AtomicBool = AtomicBool::new(false);
static CADENCE: AtomicBool = AtomicBool::new(false);
static TIMED: AtomicBool = AtomicBool::new(false);
static BUCKETS_FRAME: AtomicI32 = AtomicI32::new(0);

static BSP_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static BUCKETS_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static MESH_BUCKETS: AtomicIsize = AtomicIsize::new(0);
static FADE_BUCKETS: AtomicIsize = AtomicIsize::new(0);
static CAP_BUCKETS: AtomicIsize = AtomicIsize::new(0);
static STATIC_SHADOW_BUCKET: AtomicIsize = AtomicIsize::new(0);
static MESH_SHADOW_BUCKET: AtomicIsize = AtomicIsize::new(0);

#[inline]
pub fn set_alloy_active(active: bool) {
    ALLOY_ACTIVE.store(active, Ordering::Release);
}

#[inline]
fn is_world_scene(scene: isize) -> bool {
    scene != 0 && unsafe { Scene::new(scene).bsp_root() } != 0
}

unsafe fn clear_pair_counts(list: isize) {
    if list == 0 {
        return;
    }
    let head = unsafe { &*(core::ptr::with_exposed_provenance::<ExoArrayRec>(list as usize)) };
    if head.items == 0 || head.alloc <= 0 {
        return;
    }
    let pairs = core::ptr::with_exposed_provenance_mut::<ExoArrayRec>(head.items as usize);
    for k in 0..(head.alloc as usize) {
        unsafe { (*pairs.add(k)).count = 0 };
    }
}

unsafe fn thin_tile_lists() {
    let mesh = MESH_BUCKETS.load(Ordering::Acquire);
    if mesh == 0 {
        return;
    }
    let fade = FADE_BUCKETS.load(Ordering::Acquire);
    let cap = CAP_BUCKETS.load(Ordering::Acquire);
    let sshadow = STATIC_SHADOW_BUCKET.load(Ordering::Acquire);
    let mshadow = MESH_SHADOW_BUCKET.load(Ordering::Acquire);
    unsafe {
        clear_pair_counts(mesh);
        clear_pair_counts(fade);
        if cap != 0 {
            (*core::ptr::with_exposed_provenance_mut::<ExoArrayRec>(cap as usize)).count = 0;
        }
        if sshadow != 0 {
            (*core::ptr::with_exposed_provenance_mut::<ExoArrayRec>(sshadow as usize)).count = 0;
        }
        if mshadow != 0 {
            (*core::ptr::with_exposed_provenance_mut::<ExoArrayRec>(mshadow as usize)).count = 0;
        }
    }
}

pub fn init(ctx: &mut HostContext<'_>, skip_boot: i32, timed_boot: bool) {
    let dec = decide_scene_walk(skip_boot);
    let skip_bsp = dec.skip_bsp != 0;
    let skip_buckets = dec.skip_buckets != 0;
    let mut cadence = dec.cadence != 0;

    if cadence {
        let mb = ctx.symbols.resolve(ctx.builds, SymId::MeshBuckets);
        let fb = ctx.symbols.resolve(ctx.builds, SymId::FadeBuckets);
        let cb = ctx.symbols.resolve(ctx.builds, SymId::CapBuckets);
        let sb = ctx.symbols.resolve(ctx.builds, SymId::StaticShadowBucket);
        let msb = ctx.symbols.resolve(ctx.builds, SymId::MeshShadowBucket);
        MESH_BUCKETS.store(if mb > 0 { mb } else { 0 }, Ordering::Release);
        FADE_BUCKETS.store(if fb > 0 { fb } else { 0 }, Ordering::Release);
        CAP_BUCKETS.store(if cb > 0 { cb } else { 0 }, Ordering::Release);
        STATIC_SHADOW_BUCKET.store(if sb > 0 { sb } else { 0 }, Ordering::Release);
        MESH_SHADOW_BUCKET.store(if msb > 0 { msb } else { 0 }, Ordering::Release);

        let mut missing = String::new();
        if mb <= 0 {
            missing.push_str(" meshbuckets");
        }
        if fb <= 0 {
            missing.push_str(" fadebuckets");
        }
        if cb <= 0 {
            missing.push_str(" capbuckets");
        }
        if sb <= 0 {
            missing.push_str(" staticshadowbucket");
        }
        if msb <= 0 {
            missing.push_str(" meshshadowbucket");
        }
        if !missing.is_empty() {
            cadence = false;
            ctx.log
                .info(&format!("SceneWalk: alloy.skipbuckets=2 refused -- unresolved:{missing}"));
        }
    }

    // Store owner state ahead of hook installation so early callbacks see consistent flags.
    SKIP_BSP.store(skip_bsp, Ordering::Release);
    SKIP_BUCKETS.store(skip_buckets, Ordering::Release);
    CADENCE.store(cadence, Ordering::Release);
    TIMED.store(timed_boot, Ordering::Release);
    BUCKETS_FRAME.store(0, Ordering::Release);

    let bsp = ctx.hooks.install_sym(
        SymId::ManageSceneBSP,
        on_bsp as *const () as usize as isize,
    );
    let buckets = ctx.hooks.install_sym(
        SymId::AddPartsToDrawBuckets,
        on_buckets as *const () as usize as isize,
    );
    BSP_ORIG.store(core::ptr::with_exposed_provenance_mut(bsp as usize), Ordering::Release);
    BUCKETS_ORIG.store(
        core::ptr::with_exposed_provenance_mut(buckets as usize),
        Ordering::Release,
    );

    if bsp == 0 || buckets == 0 {
        ctx.log.info(&format!(
            "SceneWalk: REFUSED -- {}{}did not hook; the engine's scene walk runs beside Alloy's and alloy.skipbuckets does nothing",
            if bsp == 0 { "ManageSceneBSP " } else { "" },
            if buckets == 0 { "AddPartsToDrawBuckets " } else { "" },
        ));
    }

    let detail = if skip_bsp {
        String::from(" (default): ManageSceneBSP and AddPartsToDrawBuckets both stand down on an Alloy world frame")
    } else if skip_buckets {
        String::from(": EXPERIMENT -- the world scene's AddPartsToDrawBuckets is SKIPPED while Alloy draws (expect no gob parts)")
    } else if cadence {
        format!(": the tile-part loops of AddPartsToDrawBuckets run every {BUCKETS_EVERY}th frame while Alloy draws")
    } else {
        String::from(": both engine walks run beside Alloy's (the A/B)")
    };
    let timing = if timed_boot {
        " -- timed into [zones]"
    } else {
        " -- untimed (alloy.enginezones=0)"
    };
    ctx.log
        .info(&format!("SceneWalk: alloy.skipbuckets={skip_boot}{detail}{timing}"));
}

unsafe extern "C" fn on_bsp(scene: isize) -> i64 {
    let world = is_world_scene(scene);
    if world && SKIP_BSP.load(Ordering::Acquire) && ALLOY_ACTIVE.load(Ordering::Acquire) {
        return 0;
    }
    let time = world && TIMED.load(Ordering::Acquire);
    let t = if time { frame_zones::now() } else { 0 };
    let r = if let Some(orig) = unsafe { read_trampoline::<fns::ManageSceneBSPFn>(&BSP_ORIG) } {
        unsafe { orig(scene) }
    } else {
        0
    };
    if time {
        frame_zones::add(ZONE_BSP, t, 0);
    }
    r
}

unsafe extern "C" fn on_buckets(scene: isize) -> i64 {
    let world = is_world_scene(scene);
    let alloy = ALLOY_ACTIVE.load(Ordering::Acquire);
    if world && SKIP_BUCKETS.load(Ordering::Acquire) && alloy {
        return 0;
    }
    if world && CADENCE.load(Ordering::Acquire) && alloy {
        let f = BUCKETS_FRAME.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        if should_thin_buckets(f) {
            unsafe { thin_tile_lists() };
        }
    }
    let time = world && TIMED.load(Ordering::Acquire);
    let t = if time { frame_zones::now() } else { 0 };
    let r = if let Some(orig) =
        unsafe { read_trampoline::<fns::AddPartsToDrawBucketsFn>(&BUCKETS_ORIG) }
    {
        unsafe { orig(scene) }
    } else {
        0
    };
    if time {
        frame_zones::add(ZONE_BUCKETS, t, 0);
    }
    r
}
