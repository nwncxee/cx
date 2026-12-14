//! Verus-verified per-frame timing zone & event accumulators (`managed/Framework/FrameZones.cs`).
//!
//! Tracks two thread rows (Game = 0, Render = 1), 76 timing zones (0..12 top-level, 12 = Nested,
//! 13..76 sub-zones), 25 per-frame event counters, bounded enroll frame samples, blame selection,
//! and hitch/stall classification. Zero heap allocation on per-frame paths.

extern crate alloc;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROWS: usize = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_GAME: usize = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROW_RENDER: usize = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_ENROLL: usize = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_UI: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_PRESENT: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_NET: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_PACE: usize = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NESTED_IDX: usize = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLAME_LEN: usize = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_COUNT: usize = 76;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TOTAL_ZONES: usize = ROWS * ZONE_COUNT;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_ENROLL: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_COUNT: usize = 25;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENROLL_CAP: usize = 1024;

pub const HITCH_FACTOR: f32 = 1.5;
pub const STALL_MS: f32 = 100.0;
pub const INIT_HITCH_MS: f32 = 16.7;
pub const MIN_HITCH_MS: f32 = 2.0;

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub const fn init_hitch_ms() -> f32 {
    INIT_HITCH_MS
}

#[derive(Clone, Debug)]
pub struct FrameZonesCore {
    pub frame: [i64; TOTAL_ZONES],
    pub sum: [i64; TOTAL_ZONES],
    pub worst: [i64; TOTAL_ZONES],
    pub worst_drew: [i64; TOTAL_ZONES],
    pub hitch: [i64; TOTAL_ZONES],
    pub mean: [i64; ZONE_COUNT],
    pub blame: [i32; BLAME_LEN],

    pub ev_frame: [i32; EV_COUNT],
    pub ev_sum: [i64; EV_COUNT],
    pub ev_hitch: [i64; EV_COUNT],

    pub enroll_ticks: [i64; ENROLL_CAP],
    pub enroll_n: usize,
    pub enroll_marked: bool,

    pub dt_sum: i64,
    pub dt_worst: i64,
    pub dt_worst_drew: i64,
    pub dt_hitch: i64,
    pub dt_no_stall: i64,
    pub frames: i32,
    pub hitch_n: i32,
    pub frames_no_stall: i32,
    pub hitch_ms: f32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExFrameZonesCore(FrameZonesCore);

    pub open spec fn spec_sat_add_i64(a: i64, b: i64) -> i64 {
        if b > 0 && a > i64::MAX - b {
            i64::MAX
        } else if b < 0 && a < i64::MIN - b {
            i64::MIN
        } else {
            (a + b) as i64
        }
    }

    pub open spec fn spec_sat_sub_i64(a: i64, b: i64) -> i64 {
        if b < 0 && a > i64::MAX + b {
            i64::MAX
        } else if b > 0 && a < i64::MIN + b {
            i64::MIN
        } else {
            (a - b) as i64
        }
    }

    pub open spec fn spec_sat_add_i32(a: i32, b: i32) -> i32 {
        if b > 0 && a > i32::MAX - b {
            i32::MAX
        } else if b < 0 && a < i32::MIN - b {
            i32::MIN
        } else {
            (a + b) as i32
        }
    }

    pub open spec fn spec_top_level_prefix(frame: Seq<i64>, row_base: int, k: int) -> i64
        decreases k,
    {
        if k <= 0 {
            0i64
        } else {
            spec_sat_add_i64(spec_top_level_prefix(frame, row_base, k - 1), frame[row_base + k - 1])
        }
    }

    pub open spec fn spec_drew_slot(frame: Seq<i64>, rr: int, ii: int) -> bool {
        frame[rr * (ZONE_COUNT as int) + ii] != 0i64
    }

    pub open spec fn frame_zones_wf(s: &FrameZonesCore) -> bool {
        s.enroll_n <= ENROLL_CAP
            && s.frames >= 0
            && s.hitch_n >= 0
            && s.frames_no_stall >= 0
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_sat_add_i64(a, b),
))]
pub const fn sat_add_i64(a: i64, b: i64) -> i64 {
    if b > 0 && a > i64::MAX - b {
        i64::MAX
    } else if b < 0 && a < i64::MIN - b {
        i64::MIN
    } else {
        a + b
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_sat_sub_i64(a, b),
))]
pub const fn sat_sub_i64(a: i64, b: i64) -> i64 {
    if b < 0 && a > i64::MAX + b {
        i64::MAX
    } else if b > 0 && a < i64::MIN + b {
        i64::MIN
    } else {
        a - b
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_sat_add_i32(a, b),
))]
pub const fn sat_add_i32(a: i32, b: i32) -> i32 {
    if b > 0 && a > i32::MAX - b {
        i32::MAX
    } else if b < 0 && a < i32::MIN - b {
        i32::MIN
    } else {
        a + b
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == if delta > 0 && every > 1 {
            if delta > i64::MAX / (every as i64) { i64::MAX } else { (delta * (every as i64)) as i64 }
        } else if delta > 0 {
            delta
        } else {
            0i64
        },
        r >= 0,
))]
pub fn scale_sampled_ticks(delta: i64, every: i32) -> i64 {
    if delta <= 0 {
        0
    } else if every <= 1 {
        delta
    } else {
        let factor = every as i64;
        if delta > i64::MAX / factor {
            i64::MAX
        } else {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(delta * factor <= i64::MAX) by (nonlinear_arith)
                    requires delta > 0, factor > 1, delta <= i64::MAX / factor;
            }
            delta * factor
        }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < ROWS,
        (row >= 0 && (row as usize) < ROWS) ==> r == (row as usize),
        (row < 0 || (row as usize) >= ROWS) ==> r == 0usize,
))]
pub const fn clamp_row(row: i32) -> usize {
    if row >= 0 && (row as usize) < ROWS {
        row as usize
    } else {
        0
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn classify_frame_dt(dt: i64, freq: i64, hitch_ms: f32) -> (bool, bool) {
    if freq <= 0 {
        return (true, false);
    }
    let ms = (dt as f64) * 1000.0 / (freq as f64);
    (ms <= STALL_MS as f64, ms > hitch_ms as f64)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn next_hitch_ms(dt_no_stall: i64, frames_no_stall: i32, freq: i64) -> f32 {
    if frames_no_stall <= 0 || freq <= 0 {
        return INIT_HITCH_MS;
    }
    let mean_ms = ((dt_no_stall as f64) * 1000.0 / (freq as f64) / (frames_no_stall as f64)) as f32;
    let scaled = mean_ms * HITCH_FACTOR;
    if scaled > MIN_HITCH_MS { scaled } else { MIN_HITCH_MS }
}

/// Picks the dominant excess zone (`0..NESTED_IDX`) on a hitch frame, or `NESTED_IDX` (`diffuse`)
/// when no single zone accounts for strictly more than half of the positive excess ticks.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        frame@.len() >= NESTED_IDX,
        mean@.len() >= NESTED_IDX,
    ensures
        r <= NESTED_IDX,
))]
pub fn compute_blame_index(frame: &[i64], mean: &[i64]) -> usize {
    let mut total: i64 = 0;
    let mut best: i64 = 0;
    let mut who: usize = NESTED_IDX;
    let mut i: usize = 0;
    while i < NESTED_IDX {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= NESTED_IDX,
                frame@.len() >= NESTED_IDX,
                mean@.len() >= NESTED_IDX,
                who <= NESTED_IDX,
                total >= 0,
                best >= 0,
                best <= total,
            ]);
            verus_builtin::decreases(NESTED_IDX - i);
        });
        let x = sat_sub_i64(frame[i], mean[i]);
        if x > 0 {
            total = sat_add_i64(total, x);
            if x > best {
                best = x;
                who = i;
            }
        }
        i += 1;
    }
    let rest = sat_sub_i64(total, best);
    if best > rest {
        who
    } else {
        NESTED_IDX
    }
}

/// Sums top-level zone ticks (`0..NESTED_IDX`) for `row` in flat array `frame`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        frame@.len() >= TOTAL_ZONES,
        row < ROWS,
    ensures
        r == spec_top_level_prefix(frame@, (row as int) * (ZONE_COUNT as int), NESTED_IDX as int),
))]
pub fn sum_top_level_row(frame: &[i64], row: usize) -> i64 {
    let base = row * ZONE_COUNT;
    let mut acc: i64 = 0;
    let mut i: usize = 0;
    while i < NESTED_IDX {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= NESTED_IDX,
                row < ROWS,
                base == row * ZONE_COUNT,
                frame@.len() >= TOTAL_ZONES,
                acc == spec_top_level_prefix(frame@, base as int, i as int),
            ]);
            verus_builtin::decreases(NESTED_IDX - i);
        });
        acc = sat_add_i64(acc, frame[base + i]);
        i += 1;
    }
    acc
}

/// Sorts `buf[0..len]` in ascending order via insertion sort (zero heap allocation).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        len <= old(buf)@.len(),
    ensures
        final(buf)@.len() == old(buf)@.len(),
        len > 0 ==> forall|i: int, j: int| 0 <= i <= j < (len as int) ==> final(buf)@[i] <= final(buf)@[j],
))]
pub fn sort_i64_prefix(buf: &mut [i64], len: usize) {
    if len <= 1 {
        return;
    }
    let mut i: usize = 1;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i <= len,
                len <= buf@.len(),
                buf@.len() == old(buf)@.len(),
                forall|a: int, b: int| 0 <= a <= b < i ==> buf@[a] <= buf@[b],
            ]);
            verus_builtin::decreases(len - i);
        });
        let mut j: usize = i;
        while j > 0 && buf[j - 1] > buf[j] {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    j <= i < len,
                    len <= buf@.len(),
                    buf@.len() == old(buf)@.len(),
                    forall|a: int, b: int| 0 <= a < b <= i && b != j ==> buf@[a] <= buf@[b],
                    forall|b: int| j < b <= i ==> buf@[j as int] <= buf@[b],
                ]);
                verus_builtin::decreases(j);
            });
            let tmp = buf[j - 1];
            buf[j - 1] = buf[j];
            buf[j] = tmp;
            j -= 1;
        }
        i += 1;
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        frame_zones_wf(&r),
        r.frames == 0,
        r.hitch_n == 0,
        r.enroll_n == 0,
        !r.enroll_marked,
))]
pub fn frame_zones_new() -> FrameZonesCore {
    FrameZonesCore {
        frame: [0i64; TOTAL_ZONES],
        sum: [0i64; TOTAL_ZONES],
        worst: [0i64; TOTAL_ZONES],
        worst_drew: [0i64; TOTAL_ZONES],
        hitch: [0i64; TOTAL_ZONES],
        mean: [0i64; ZONE_COUNT],
        blame: [0i32; BLAME_LEN],
        ev_frame: [0i32; EV_COUNT],
        ev_sum: [0i64; EV_COUNT],
        ev_hitch: [0i64; EV_COUNT],
        enroll_ticks: [0i64; ENROLL_CAP],
        enroll_n: 0,
        enroll_marked: false,
        dt_sum: 0,
        dt_worst: 0,
        dt_worst_drew: 0,
        dt_hitch: 0,
        dt_no_stall: 0,
        frames: 0,
        hitch_n: 0,
        frames_no_stall: 0,
        hitch_ms: init_hitch_ms(),
    }
}

impl FrameZonesCore {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        frame_zones_new()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            frame_zones_wf(self),
            row < ROWS,
            zone < ZONE_COUNT,
        ensures
            r == self.frame@[(row as int) * (ZONE_COUNT as int) + (zone as int)],
    ))]
    pub fn zone_ticks(&self, row: usize, zone: usize) -> i64 {
        self.frame[row * ZONE_COUNT + zone]
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            frame_zones_wf(old(self)),
            row < ROWS,
            zone < ZONE_COUNT,
        ensures
            frame_zones_wf(final(self)),
            final(self).frame@[(row as int) * (ZONE_COUNT as int) + (zone as int)] == val,
    ))]
    pub fn set_frame_zone(&mut self, row: usize, zone: usize, val: i64) {
        self.frame[row * ZONE_COUNT + zone] = val;
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            frame_zones_wf(old(self)),
        ensures
            frame_zones_wf(final(self)),
            (row < ROWS && zone < ZONE_COUNT && delta > 0) ==>
                final(self).frame@[(row as int) * (ZONE_COUNT as int) + (zone as int)]
                    == spec_sat_add_i64(old(self).frame@[(row as int) * (ZONE_COUNT as int) + (zone as int)], delta),
            (row >= ROWS || zone >= ZONE_COUNT || delta <= 0) ==>
                final(self).frame@ == old(self).frame@,
    ))]
    pub fn add_ticks(&mut self, row: usize, zone: usize, delta: i64) {
        if row < ROWS && zone < ZONE_COUNT && delta > 0 {
            let idx = row * ZONE_COUNT + zone;
            self.frame[idx] = sat_add_i64(self.frame[idx], delta);
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            frame_zones_wf(old(self)),
        ensures
            frame_zones_wf(final(self)),
    ))]
    pub fn add_sampled(&mut self, row: usize, zone: usize, delta: i64, every: i32) {
        if row < ROWS && zone < ZONE_COUNT && delta > 0 {
            let idx = row * ZONE_COUNT + zone;
            let scaled = scale_sampled_ticks(delta, every);
            self.frame[idx] = sat_add_i64(self.frame[idx], scaled);
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            frame_zones_wf(self),
            row < ROWS,
        ensures
            r == spec_top_level_prefix(self.frame@, (row as int) * (ZONE_COUNT as int), NESTED_IDX as int),
    ))]
    pub fn top_level_ticks(&self, row: usize) -> i64 {
        sum_top_level_row(&self.frame, row)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            frame_zones_wf(old(self)),
        ensures
            frame_zones_wf(final(self)),
            final(self).enroll_marked == old(self).enroll_marked,
            (ev < EV_COUNT) ==> final(self).ev_frame@[ev as int]
                == spec_sat_add_i32(old(self).ev_frame@[ev as int], n),
    ))]
    pub fn count(&mut self, ev: usize, n: i32) {
        if ev < EV_COUNT {
            self.ev_frame[ev] = sat_add_i32(self.ev_frame[ev], n);
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            frame_zones_wf(old(self)),
        ensures
            frame_zones_wf(final(self)),
            final(self).enroll_marked,
            final(self).ev_frame@[EV_ENROLL as int]
                == spec_sat_add_i32(old(self).ev_frame@[EV_ENROLL as int], 1),
    ))]
    pub fn mark_enroll_frame(&mut self) {
        self.enroll_marked = true;
        self.count(EV_ENROLL, 1);
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            frame_zones_wf(old(self)),
        ensures
            frame_zones_wf(final(self)),
            forall|i: int| 0 <= i < (TOTAL_ZONES as int) ==> final(self).frame@[i] == 0i64,
    ))]
    pub fn discard(&mut self) {
        let mut i: usize = 0;
        while i < TOTAL_ZONES {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= TOTAL_ZONES,
                    frame_zones_wf(self),
                    forall|k: int| 0 <= k < (i as int) ==> self.frame@[k] == 0i64,
                ]);
                verus_builtin::decreases(TOTAL_ZONES - i);
            });
            self.frame[i] = 0;
            i += 1;
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            frame_zones_wf(self),
        ensures
            r == exists|rr: int, ii: int|
                0 <= rr < (ROWS as int)
                    && 0 <= ii < (ZONE_NET as int)
                    && ii != (ZONE_UI as int)
                    && ii != (ZONE_PRESENT as int)
                    && #[trigger] spec_drew_slot(self.frame@, rr, ii),
    ))]
    pub fn drew(&self) -> bool {
        let mut r: usize = 0;
        while r < ROWS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    r <= ROWS,
                    frame_zones_wf(self),
                    forall|rr: int, ii: int|
                        0 <= rr < (r as int) && 0 <= ii < (ZONE_NET as int)
                            && ii != (ZONE_UI as int) && ii != (ZONE_PRESENT as int)
                            ==> !(#[trigger] spec_drew_slot(self.frame@, rr, ii)),
                ]);
                verus_builtin::decreases(ROWS - r);
            });
            let mut i: usize = 0;
            while i < ZONE_NET {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        r < ROWS,
                        i <= ZONE_NET,
                        frame_zones_wf(self),
                        forall|rr: int, ii: int|
                            0 <= rr < (r as int) && 0 <= ii < (ZONE_NET as int)
                                && ii != (ZONE_UI as int) && ii != (ZONE_PRESENT as int)
                                ==> !(#[trigger] spec_drew_slot(self.frame@, rr, ii)),
                        forall|ii: int|
                            0 <= ii < (i as int)
                                && ii != (ZONE_UI as int) && ii != (ZONE_PRESENT as int)
                                ==> !(#[trigger] spec_drew_slot(self.frame@, r as int, ii)),
                    ]);
                    verus_builtin::decreases(ZONE_NET - i);
                });
                if i != ZONE_UI && i != ZONE_PRESENT && self.frame[r * ZONE_COUNT + i] != 0 {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(spec_drew_slot(self.frame@, r as int, i as int));
                    }
                    return true;
                }
                i += 1;
            }
            r += 1;
        }
        false
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            frame_zones_wf(old(self)),
        ensures
            frame_zones_wf(final(self)),
            !final(self).enroll_marked,
            final(self).frames == spec_sat_add_i32(old(self).frames, 1),
            forall|i: int| 0 <= i < (TOTAL_ZONES as int) ==> final(self).frame@[i] == 0i64,
            forall|e: int| 0 <= e < (EV_COUNT as int) ==> final(self).ev_frame@[e] == 0i32,
            r ==> final(self).hitch_n == spec_sat_add_i32(old(self).hitch_n, 1),
            !r ==> final(self).hitch_n == old(self).hitch_n,
    ))]
    pub fn end_frame(&mut self, dt: i64, freq: i64) -> bool {
        self.dt_sum = sat_add_i64(self.dt_sum, dt);
        self.frames = sat_add_i32(self.frames, 1);

        let (within_stall, gt_hitch) = classify_frame_dt(dt, freq, self.hitch_ms);
        if within_stall {
            self.dt_no_stall = sat_add_i64(self.dt_no_stall, dt);
            self.frames_no_stall = sat_add_i32(self.frames_no_stall, 1);
        }

        let d = self.drew();
        if dt > self.dt_worst {
            self.dt_worst = dt;
            let mut i: usize = 0;
            while i < TOTAL_ZONES {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i <= TOTAL_ZONES,
                        frame_zones_wf(self),
                    ]);
                    verus_builtin::decreases(TOTAL_ZONES - i);
                });
                self.worst[i] = self.frame[i];
                i += 1;
            }
        }
        if dt > self.dt_worst_drew && d {
            self.dt_worst_drew = dt;
            let mut i: usize = 0;
            while i < TOTAL_ZONES {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i <= TOTAL_ZONES,
                        frame_zones_wf(self),
                    ]);
                    verus_builtin::decreases(TOTAL_ZONES - i);
                });
                self.worst_drew[i] = self.frame[i];
                i += 1;
            }
        }

        if self.enroll_marked && self.enroll_n < ENROLL_CAP {
            self.enroll_ticks[self.enroll_n] = self.frame[ZONE_ENROLL];
            self.enroll_n += 1;
        }
        self.enroll_marked = false;

        let hitch = gt_hitch && within_stall && d;
        if hitch {
            self.hitch_n = sat_add_i32(self.hitch_n, 1);
            self.dt_hitch = sat_add_i64(self.dt_hitch, dt);
            let b = compute_blame_index(&self.frame, &self.mean);
            self.blame[b] = sat_add_i32(self.blame[b], 1);
        }

        let mut i: usize = 0;
        while i < TOTAL_ZONES {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= TOTAL_ZONES,
                    frame_zones_wf(self),
                    forall|k: int| 0 <= k < (i as int) ==> self.frame@[k] == 0i64,
                ]);
                verus_builtin::decreases(TOTAL_ZONES - i);
            });
            let v = self.frame[i];
            self.sum[i] = sat_add_i64(self.sum[i], v);
            if hitch {
                self.hitch[i] = sat_add_i64(self.hitch[i], v);
            }
            self.frame[i] = 0;
            i += 1;
        }

        let mut e: usize = 0;
        while e < EV_COUNT {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    e <= EV_COUNT,
                    frame_zones_wf(self),
                    forall|k: int| 0 <= k < (TOTAL_ZONES as int) ==> self.frame@[k] == 0i64,
                    forall|k: int| 0 <= k < (e as int) ==> self.ev_frame@[k] == 0i32,
                ]);
                verus_builtin::decreases(EV_COUNT - e);
            });
            let v = self.ev_frame[e] as i64;
            self.ev_sum[e] = sat_add_i64(self.ev_sum[e], v);
            if hitch {
                self.ev_hitch[e] = sat_add_i64(self.ev_hitch[e], v);
            }
            self.ev_frame[e] = 0;
            e += 1;
        }

        hitch
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            frame_zones_wf(old(self)),
        ensures
            frame_zones_wf(final(self)),
            final(self).frame@ == old(self).frame@,
            final(self).frames == 0,
            final(self).hitch_n == 0,
            final(self).enroll_n == 0,
            final(self).dt_sum == 0,
            final(self).dt_worst == 0,
            final(self).dt_worst_drew == 0,
            final(self).dt_hitch == 0,
            final(self).dt_no_stall == 0,
            final(self).frames_no_stall == 0,
    ))]
    pub fn reset_period(&mut self, freq: i64) {
        let frames = if self.frames > 0 { self.frames } else { 1 };
        if self.frames_no_stall > 0 {
            self.hitch_ms = next_hitch_ms(self.dt_no_stall, self.frames_no_stall, freq);
        }
        self.dt_no_stall = 0;
        self.frames_no_stall = 0;

        let mut b: usize = 0;
        while b < BLAME_LEN {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([b <= BLAME_LEN, frame_zones_wf(self), self.frame@ == old(self).frame@]);
                verus_builtin::decreases(BLAME_LEN - b);
            });
            self.blame[b] = 0;
            b += 1;
        }

        let mut z: usize = 0;
        while z < ZONE_COUNT {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([z <= ZONE_COUNT, frames >= 1, frame_zones_wf(self), self.frame@ == old(self).frame@]);
                verus_builtin::decreases(ZONE_COUNT - z);
            });
            self.mean[z] = self.sum[z] / (frames as i64);
            z += 1;
        }

        let mut i: usize = 0;
        while i < TOTAL_ZONES {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= TOTAL_ZONES, frame_zones_wf(self), self.frame@ == old(self).frame@]);
                verus_builtin::decreases(TOTAL_ZONES - i);
            });
            self.hitch[i] = 0;
            self.sum[i] = 0;
            self.worst[i] = 0;
            self.worst_drew[i] = 0;
            i += 1;
        }

        let mut e: usize = 0;
        while e < EV_COUNT {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([e <= EV_COUNT, frame_zones_wf(self), self.frame@ == old(self).frame@]);
                verus_builtin::decreases(EV_COUNT - e);
            });
            self.ev_sum[e] = 0;
            self.ev_hitch[e] = 0;
            e += 1;
        }

        self.dt_hitch = 0;
        self.hitch_n = 0;
        self.enroll_n = 0;
        self.dt_sum = 0;
        self.dt_worst = 0;
        self.dt_worst_drew = 0;
        self.frames = 0;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            frame_zones_wf(old(self)),
        ensures
            frame_zones_wf(final(self)),
            final(self).frames == 0,
            final(self).hitch_n == 0,
            final(self).enroll_n == 0,
            !final(self).enroll_marked,
            forall|i: int| 0 <= i < (TOTAL_ZONES as int) ==> final(self).frame@[i] == 0i64,
            forall|z: int| 0 <= z < (ZONE_COUNT as int) ==> final(self).mean@[z] == 0i64,
            forall|e: int| 0 <= e < (EV_COUNT as int) ==> final(self).ev_frame@[e] == 0i32,
    ))]
    pub fn reset_all(&mut self) {
        self.discard();
        self.reset_period(0);
        let mut z: usize = 0;
        while z < ZONE_COUNT {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    z <= ZONE_COUNT,
                    frame_zones_wf(self),
                    forall|k: int| 0 <= k < (TOTAL_ZONES as int) ==> self.frame@[k] == 0i64,
                    forall|k: int| 0 <= k < (z as int) ==> self.mean@[k] == 0i64,
                ]);
                verus_builtin::decreases(ZONE_COUNT - z);
            });
            self.mean[z] = 0;
            z += 1;
        }
        let mut e: usize = 0;
        while e < EV_COUNT {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    e <= EV_COUNT,
                    frame_zones_wf(self),
                    forall|k: int| 0 <= k < (TOTAL_ZONES as int) ==> self.frame@[k] == 0i64,
                    forall|k: int| 0 <= k < (ZONE_COUNT as int) ==> self.mean@[k] == 0i64,
                    forall|k: int| 0 <= k < (e as int) ==> self.ev_frame@[k] == 0i32,
                ]);
                verus_builtin::decreases(EV_COUNT - e);
            });
            self.ev_frame[e] = 0;
            e += 1;
        }
        let mut t: usize = 0;
        while t < ENROLL_CAP {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    t <= ENROLL_CAP,
                    frame_zones_wf(self),
                    forall|k: int| 0 <= k < (TOTAL_ZONES as int) ==> self.frame@[k] == 0i64,
                    forall|k: int| 0 <= k < (ZONE_COUNT as int) ==> self.mean@[k] == 0i64,
                    forall|k: int| 0 <= k < (EV_COUNT as int) ==> self.ev_frame@[k] == 0i32,
                ]);
                verus_builtin::decreases(ENROLL_CAP - t);
            });
            self.enroll_ticks[t] = 0;
            t += 1;
        }
        self.enroll_marked = false;
        self.hitch_ms = init_hitch_ms();
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            frame_zones_wf(self),
        ensures
            r.0 == self.enroll_n,
    ))]
    pub fn enroll_p99_p50(&self) -> (usize, i64, i64) {
        let n = self.enroll_n;
        if n == 0 {
            return (0, 0, 0);
        }
        let mut buf = [0i64; ENROLL_CAP];
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n <= ENROLL_CAP,
                ]);
                verus_builtin::decreases(n - i);
            });
            buf[i] = self.enroll_ticks[i];
            i += 1;
        }
        sort_i64_prefix(&mut buf, n);
        // n <= 1024 so n * 99 <= 101376 (well within usize) and idx99 < n.
        let p99_idx = (n * 99) / 100;
        let p50_idx = n / 2;
        (n, buf[p99_idx], buf[p50_idx])
    }
}

impl Default for FrameZonesCore {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_add_drew_and_hitch_blame() {
        let mut fz = FrameZonesCore::new();
        // UI/Present/Net/Pace alone do not count as drew()
        fz.add_ticks(ROW_GAME, ZONE_UI, 500);
        fz.add_ticks(ROW_GAME, ZONE_PACE, 700);
        assert!(!fz.drew());
        assert_eq!(fz.top_level_ticks(ROW_GAME), 1200);
        let hitch0 = fz.end_frame(20_000, 1_000_000); // 20ms > 16.7ms, <= 100ms, !drew
        assert!(!hitch0);
        assert_eq!(fz.hitch_n, 0);
        assert_eq!(fz.dt_worst, 20_000);
        assert_eq!(fz.dt_worst_drew, 0);

        // Alloy (idx 3 < ZONE_UI) counts as drew() -> hitch!
        fz.add_ticks(ROW_GAME, 3, 100);
        fz.mark_enroll_frame();
        assert!(fz.drew());
        let hitch1 = fz.end_frame(20_000, 1_000_000);
        assert!(hitch1);
        assert_eq!(fz.hitch_n, 1);
        assert_eq!(fz.blame[3], 1);
        assert_eq!(fz.worst_drew[3], 100);
        assert_eq!(fz.hitch[3], 100);
        assert_eq!(fz.ev_hitch[EV_ENROLL], 1);
        assert_eq!(fz.ev_sum[EV_ENROLL], 1);
        assert_eq!(fz.enroll_n, 1);

        let (n, p99, p50) = fz.enroll_p99_p50();
        assert_eq!(n, 1);
        assert_eq!(p99, 0);
        assert_eq!(p50, 0);
    }

    #[test]
    fn discard_period_reset_and_percentile() {
        let mut fz = FrameZonesCore::new();
        fz.add_ticks(ROW_GAME, 3, 250);
        fz.discard();
        assert_eq!(fz.zone_ticks(ROW_GAME, 3), 0);

        fz.set_frame_zone(ROW_GAME, ZONE_ENROLL, 1_000_000);
        fz.mark_enroll_frame();
        fz.end_frame(20_000, 1_000_000);
        assert_eq!(fz.enroll_p99_p50(), (1, 1_000_000, 1_000_000));

        fz.reset_period(1_000_000);
        assert_eq!(fz.frames, 0);
        assert!(fz.hitch_ms > 25.0 && fz.hitch_ms < 35.0);
        assert_eq!(fz.enroll_n, 0);
        assert_eq!(fz.mean[ZONE_ENROLL], 1_000_000);

        fz.reset_all();
        assert_eq!(fz.mean[ZONE_ENROLL], 0);
        assert_eq!(fz.hitch_ms, INIT_HITCH_MS);
    }
}
