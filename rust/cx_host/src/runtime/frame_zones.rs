//! Host singleton backing `FrameZones`: OS monotonic clocks, per-thread Game/Render rows,
//! and lock-protected access to `cx_core::framework::frame_zones::FrameZonesCore`.

use core::sync::atomic::{AtomicU64, Ordering};

use cx_core::framework::frame_zones::{
    BLAME_LEN, EV_COUNT, FrameZonesCore, ROW_GAME, ROW_RENDER, ROWS, TOTAL_ZONES, ZONE_COUNT,
    clamp_row, frame_zones_new,
};

use crate::platform::clock;
use crate::platform::sync::{LazyGlobal, SpinMutex};

static CORE: LazyGlobal<SpinMutex<FrameZonesCore>> = LazyGlobal::new();

// Threads that claimed `RowRender` via `use_row(ROW_RENDER)`. All others default to `ROW_GAME`.
static RENDER_TIDS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

#[inline]
fn core_lock() -> &'static SpinMutex<FrameZonesCore> {
    CORE.get_or_init(|| SpinMutex::new(frame_zones_new()))
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FrameZonesSnapshot {
    pub sum: [i64; TOTAL_ZONES],
    pub worst: [i64; TOTAL_ZONES],
    pub worst_drew: [i64; TOTAL_ZONES],
    pub hitch: [i64; TOTAL_ZONES],
    pub ev_sum: [i64; EV_COUNT],
    pub ev_hitch: [i64; EV_COUNT],
    pub dt_sum: i64,
    pub dt_worst: i64,
    pub dt_worst_drew: i64,
    pub dt_hitch: i64,
    pub enroll_p99_ticks: i64,
    pub enroll_p50_ticks: i64,
    pub blame: [i32; BLAME_LEN],
    pub frames: i32,
    pub hitch_n: i32,
    pub enroll_n: i32,
    pub hitch_ms: f32,
}

/// High-resolution monotonic timestamp in ticks matching .NET `Stopwatch.GetTimestamp()`.
#[inline]
pub fn now() -> i64 {
    clock::monotonic_ticks()
}

/// Tick frequency in ticks per second matching .NET `Stopwatch.Frequency`.
#[inline]
pub fn freq() -> i64 {
    clock::tick_frequency()
}

/// Bind the calling OS thread's timing brackets to `row` (`0 = Game`, `1 = Render`).
pub fn use_row(row: i32) {
    let tid = clock::current_tid();
    let clamped = clamp_row(row);
    if clamped == ROW_RENDER {
        for slot in &RENDER_TIDS {
            if slot.load(Ordering::Acquire) == tid {
                return;
            }
        }
        for slot in &RENDER_TIDS {
            if slot
                .compare_exchange(0, tid, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
            {
                return;
            }
        }
    } else {
        for slot in &RENDER_TIDS {
            let _ = slot.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Acquire);
        }
    }
}

/// Return the row (`ROW_GAME` or `ROW_RENDER`) currently active for the calling thread.
#[inline]
pub fn current_row() -> usize {
    let tid = clock::current_tid();
    for slot in &RENDER_TIDS {
        if slot.load(Ordering::Acquire) == tid {
            return ROW_RENDER;
        }
    }
    ROW_GAME
}

#[inline]
pub fn ticks(zone: usize) -> i64 {
    if zone >= ZONE_COUNT {
        return 0;
    }
    let row = current_row();
    core_lock().lock().zone_ticks(row, zone)
}

#[inline]
pub fn top_level_ticks() -> i64 {
    let row = current_row();
    core_lock().lock().top_level_ticks(row)
}

#[inline]
pub fn add(zone: usize, t0: i64, minus: i64) {
    let dt = now().saturating_sub(t0).saturating_sub(minus);
    if dt > 0 && zone < ZONE_COUNT {
        let row = current_row();
        core_lock().lock().add_ticks(row, zone, dt);
    }
}

#[inline]
pub fn add_sampled(zone: usize, t0: i64, every: i32) {
    let dt = now().saturating_sub(t0);
    if dt > 0 && zone < ZONE_COUNT {
        let row = current_row();
        core_lock().lock().add_sampled(row, zone, dt, every);
    }
}

#[inline]
pub fn count(ev: usize, n: i32) {
    core_lock().lock().count(ev, n);
}

#[inline]
pub fn mark_enroll_frame() {
    core_lock().lock().mark_enroll_frame();
}

#[inline]
pub fn discard() {
    core_lock().lock().discard();
}

#[inline]
pub fn end_frame(dt: i64, freq_hz: i64) -> bool {
    core_lock().lock().end_frame(dt, freq_hz)
}

#[inline]
pub fn reset_period(freq_hz: i64) {
    core_lock().lock().reset_period(freq_hz);
}

pub fn reset_all() {
    for slot in &RENDER_TIDS {
        slot.store(0, Ordering::Release);
    }
    core_lock().lock().reset_all();
}

#[inline]
pub fn set_frame_zone(row: usize, zone: usize, val: i64) {
    if row < ROWS && zone < ZONE_COUNT {
        core_lock().lock().set_frame_zone(row, zone, val);
    }
}

#[inline]
pub fn get_frame_zone(row: usize, zone: usize) -> i64 {
    if row < ROWS && zone < ZONE_COUNT {
        core_lock().lock().zone_ticks(row, zone)
    } else {
        0
    }
}

#[inline]
pub fn set_hitch_ms(ms: f32) {
    core_lock().lock().hitch_ms = ms;
}

#[inline]
pub fn get_hitch_ms() -> f32 {
    core_lock().lock().hitch_ms
}

pub fn snapshot() -> FrameZonesSnapshot {
    let g = core_lock().lock();
    let (enroll_n, p99, p50) = g.enroll_p99_p50();
    FrameZonesSnapshot {
        sum: g.sum,
        worst: g.worst,
        worst_drew: g.worst_drew,
        hitch: g.hitch,
        ev_sum: g.ev_sum,
        ev_hitch: g.ev_hitch,
        dt_sum: g.dt_sum,
        dt_worst: g.dt_worst,
        dt_worst_drew: g.dt_worst_drew,
        dt_hitch: g.dt_hitch,
        enroll_p99_ticks: p99,
        enroll_p50_ticks: p50,
        blame: g.blame,
        frames: g.frames,
        hitch_n: g.hitch_n,
        enroll_n: enroll_n as i32,
        hitch_ms: g.hitch_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::framework::frame_zones::INIT_HITCH_MS;

    #[test]
    fn thread_row_isolation_and_snapshot_roundtrip() {
        reset_all();
        let f = freq();
        assert!(f > 0);
        assert_eq!(current_row(), ROW_GAME);

        // Record synthetic work on game thread (zone 3 = Alloy)
        let t0 = now() - f;
        add(3, t0, 0);
        let game_alloy = ticks(3);
        assert!(game_alloy >= f);

        // Spawn render thread claiming RowRender; verify isolation from game row
        let (child_seen, row_seen) = std::thread::spawn(move || {
            use_row(ROW_RENDER as i32);
            let r = current_row();
            let before = ticks(3);
            let rt0 = now() - f;
            add(3, rt0, 0);
            (before, r)
        })
        .join()
        .unwrap();

        assert_eq!(row_seen, ROW_RENDER);
        assert_eq!(child_seen, 0);
        assert_eq!(get_frame_zone(ROW_GAME, 3), game_alloy);
        assert!(get_frame_zone(ROW_RENDER, 3) >= f);

        // End a 20ms hitch frame and inspect snapshot
        reset_all();
        set_frame_zone(ROW_GAME, 3, 100);
        count(7, 3);
        let hitch = end_frame(f / 50, f);
        assert!(hitch);

        let snap = snapshot();
        assert_eq!(snap.frames, 1);
        assert_eq!(snap.hitch_n, 1);
        assert_eq!(snap.sum[3], 100);
        assert_eq!(snap.hitch[3], 100);
        assert_eq!(snap.ev_sum[7], 3);
        assert_eq!(snap.ev_hitch[7], 3);
        assert_eq!(snap.blame[3], 1);

        reset_period(f);
        let post = snapshot();
        assert_eq!(post.frames, 0);
        assert_eq!(post.hitch_n, 0);
        assert!(post.hitch_ms > 25.0 && post.hitch_ms < 35.0);

        reset_all();
        assert!((get_hitch_ms() - INIT_HITCH_MS).abs() < 1e-4);
    }
}
