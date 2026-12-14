//! Pure-Rust frame-time & model-view CPU percentile probe (`managed/Services/Perf/FrameProbe.cs`).

use alloc::format;

use cx_core::perf::cores::FrameProbeCore;

use crate::platform::clock;
use crate::runtime::knobs::KnobRef;
use crate::platform::sync::{LazyGlobal, SpinMutex};

static K_FRAMETIMES: KnobRef = KnobRef::new(b"general.frametimes");
static CORE: LazyGlobal<SpinMutex<FrameProbeCore>> = LazyGlobal::new();

#[inline]
fn core_lock() -> &'static SpinMutex<FrameProbeCore> {
    CORE.get_or_init(|| SpinMutex::new(FrameProbeCore::new()))
}

#[inline]
pub fn is_on() -> bool {
    K_FRAMETIMES.bool_or(false)
}

#[inline]
pub fn lap(t: &mut i64, running: bool) {
    let on = is_on();
    if !on {
        *t = 0;
        return;
    }
    let now = clock::monotonic_ticks();
    core_lock().lock().lap(t, running, true, now);
}

pub fn frame(dt: i64) {
    let on = is_on();
    let freq = clock::tick_frequency().max(1);
    let rep = core_lock().lock().push_frame(dt, freq, on);
    if let Some(r) = rep {
        let tick = 1000.0 / (freq as f64);
        let span_s = (r.sum_ticks as f64) * tick / 1000.0;
        crate::runtime::log::global_always(&format!(
            "[frametimes] n {} span {:.1}s frame ms: p50 {:.3} p95 {:.3} p99 {:.3} max {:.3} | model cpu ms: p50 {:.3} p95 {:.3} p99 {:.3} max {:.3}",
            r.n,
            span_s,
            (r.frame_p50 as f64) * tick,
            (r.frame_p95 as f64) * tick,
            (r.frame_p99 as f64) * tick,
            (r.frame_max as f64) * tick,
            (r.model_p50 as f64) * tick,
            (r.model_p95 as f64) * tick,
            (r.model_p99 as f64) * tick,
            (r.model_max as f64) * tick,
        ));
    }
}
