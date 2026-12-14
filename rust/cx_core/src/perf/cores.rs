//! Verus-verified performance probe, draw histogram, engine/model zones,
//! resource-source buckets, and scene-walk cores:
//! `FrameProbe`, `SceneWalkService`, `DrawStatsService`, `EngineZonesService`,
//! `ModelZonesService`, and `ResSources`.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ---- Constants ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_PROBE_CAP: usize = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_PROBE_WINDOW_SEC: i64 = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUCKETS_EVERY: i32 = 8;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_STATS_GROUPS: usize = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_STATS_PAIRS: usize = 8192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_STATS_LOG_EVERY: i32 = 900;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_STATS_PROBE_LIMIT: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_STATS_PRIORITY: i32 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_STATS_TOP_K: usize = 12;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_ZONES_MAX_DEPTH: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_ZONES_PRIORITY: i32 = 100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_ZONES_DIAG_CAP: i32 = 40;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_TGA: u16 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_PLT: u16 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_MDL: u16 = 2002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_DDS: u16 = 2033;

// `FrameZones.Zone` ordinals from `managed/Framework/FrameZones.cs`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_ENROLL: usize = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_SHADOW: usize = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_SHIM: usize = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_ALLOY: usize = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_UI: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_PRESENT: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_NET: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_RES: usize = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_AI: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_GUI: usize = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_SEAM: usize = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_DEMAND: usize = 43;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_DEM_DDS: usize = 44;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_DEM_TGA: usize = 45;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_DEM_PLT: usize = 46;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_DEM_MDL: usize = 47;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_DEM_OTHER: usize = 48;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_IMAGE: usize = 49;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_TEX_READ: usize = 50;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_TEX_DECODE: usize = 51;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_BSP: usize = 52;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_BUCKETS: usize = 53;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ZONE_BCN: usize = 54;

// `FrameZones.Ev` ordinals from `managed/Framework/FrameZones.cs`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_DEMANDS: usize = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_DDS_DEMANDS: usize = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_TGA_DEMANDS: usize = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_PLT_DEMANDS: usize = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EV_MDL_DEMANDS: usize = 14;

/// `ResSources` buckets: `0=None, 1=Key, 2=Erf, 3=Dir, 4=NwSync, 5=Other`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_SOURCE_BUCKETS: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SRC_NONE: usize = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SRC_KEY: usize = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SRC_ERF: usize = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SRC_DIR: usize = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SRC_NWSYNC: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SRC_OTHER: usize = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_NONE: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_KEY: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_ERF: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_DIR: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_NWSYNC: i32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SceneWalkDecision {
    pub skip_bsp: u8,
    pub skip_buckets: u8,
    pub cadence: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameProbeReport {
    pub n: i32,
    pub sum_ticks: i64,
    pub frame_p50: i64,
    pub frame_p95: i64,
    pub frame_p99: i64,
    pub frame_max: i64,
    pub model_p50: i64,
    pub model_p95: i64,
    pub model_p99: i64,
    pub model_max: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModelZonesSnap {
    pub calls: i64,
    pub hits: i64,
    pub misses: i64,
    pub binary: i64,
    pub ascii: i64,
    pub tile: i64,
    pub super_model: i64,
    pub other: i64,
    pub read: i64,
    pub parse: i64,
    pub ascii_parse: i64,
    pub tex: i64,
    pub deep: i64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExSceneWalkDecision(SceneWalkDecision);

    pub open spec fn spec_nearest_rank_index(n: nat, pct: int) -> int {
        if n == 0 || pct <= 0 {
            0
        } else if pct >= 100 {
            n - 1
        } else if n > 1_000_000 {
            let q = n / 100;
            let rem = n % 100;
            let rank = q * pct + (rem * pct + 99) / 100;
            if rank <= 1 { 0 } else if rank >= n { n - 1 } else { rank - 1 }
        } else {
            let rank = (pct * n + 99) / 100;
            if rank <= 1 { 0 } else if rank >= n { n - 1 } else { rank - 1 }
        }
    }
}

// ---- Verus-verified FrameProbe rank & percentile ----

/// Nearest-rank index (0-based) for `pct` over `n` sorted items (`clamp(ceil(pct * n / 100), 1, n) - 1`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_nearest_rank_index(n as nat, pct as int),
        n == 0 ==> r == 0,
        n > 0 ==> r < n,
        (n > 0 && pct <= 0) ==> r == 0,
        (n > 0 && pct >= 100) ==> r == n - 1,
        (0 < pct && pct < 100 && n > 0 && n <= 1_000_000) ==> {
            let rank = ((pct as int) * (n as int) + 99) / 100;
            r == (if rank <= 1 { 0int } else if rank >= (n as int) { n - 1 } else { rank - 1 })
        },
))]
pub fn nearest_rank_index(n: usize, pct: i32) -> usize {
    if n == 0 || pct <= 0 {
        return 0;
    }
    if pct >= 100 {
        return n - 1;
    }
    let p = pct as usize;
    if n > 1_000_000 {
        let q = n / 100;
        let rem = n % 100;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(q >= 10_000 && rem < 100);
            assert(q * p + (rem * p + 99) / 100 <= n) by (nonlinear_arith)
                requires q == n / 100, rem == n % 100, n == 100 * q + rem, 1 <= p, p < 100, q >= 10_000, rem < 100;
            assert(rem * p + 99 <= 99 * 99 + 99) by (nonlinear_arith)
                requires rem < 100, p < 100;
        }
        let rank = q * p + (rem * p + 99) / 100;
        if rank <= 1 {
            0
        } else if rank >= n {
            n - 1
        } else {
            rank - 1
        }
    } else {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(p * n <= 100_000_000) by (nonlinear_arith)
                requires p < 100, n <= 1_000_000;
        }
        let rank = (p * n + 99) / 100;
        if rank <= 1 {
            0
        } else if rank >= n {
            n - 1
        } else {
            rank - 1
        }
    }
}

/// Nearest-rank percentile value of the first `n` entries in ascending `sorted` (`0` when `n == 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        n <= sorted.len(),
    ensures
        n == 0 ==> r == 0,
        n > 0 ==> r == sorted[spec_nearest_rank_index(n as nat, pct as int)],
))]
pub fn nearest_rank(sorted: &[i64], n: usize, pct: i32) -> i64 {
    if n == 0 {
        0
    } else {
        sorted[nearest_rank_index(n, pct)]
    }
}

// ---- Verus-verified SceneWalk decisions ----

/// Map `alloy.skipbuckets` (`0..=3`) onto its three boolean walk flags.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(d =>
    ensures
        d.skip_bsp == if skip == 3 { 1u8 } else { 0u8 },
        d.skip_buckets == if skip == 1 || skip == 3 { 1u8 } else { 0u8 },
        d.cadence == if skip == 2 { 1u8 } else { 0u8 },
        !(d.skip_buckets != 0 && d.cadence != 0),
))]
pub const fn decide_scene_walk(skip: i32) -> SceneWalkDecision {
    SceneWalkDecision {
        skip_bsp: if skip == 3 { 1 } else { 0 },
        skip_buckets: if skip == 1 || skip == 3 { 1 } else { 0 },
        cadence: if skip == 2 { 1 } else { 0 },
    }
}

/// Cadence thinning predicate under `alloy.skipbuckets=2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((frame_after_inc % BUCKETS_EVERY) != 0),
))]
pub const fn should_thin_buckets(frame_after_inc: i32) -> bool {
    (frame_after_inc % BUCKETS_EVERY) != 0
}

// ---- Verus-verified DrawStats hashing ----

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (vdo ^ 1),
))]
pub const fn vdo_group_key(vdo: u64) -> u64 {
    vdo ^ 1
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cap > 0,
    ensures
        r < cap,
))]
pub const fn probe_slot(base: usize, probe: usize, cap: usize) -> usize {
    let b = base % cap;
    let p = probe % cap;
    if b < cap - p {
        b + p
    } else {
        b - (cap - p)
    }
}

// ---- Verus-verified ResSources & EngineZones mapping ----

/// Map an engine `CRes::SourceKind` integer to its `ResSources` bucket index (`0..6`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        b < RES_SOURCE_BUCKETS,
        kind == KIND_NONE ==> b == SRC_NONE,
        kind == KIND_KEY ==> b == SRC_KEY,
        kind == KIND_ERF ==> b == SRC_ERF,
        kind == KIND_DIR ==> b == SRC_DIR,
        kind == KIND_NWSYNC ==> b == SRC_NWSYNC,
        (kind != KIND_NONE && kind != KIND_KEY && kind != KIND_ERF && kind != KIND_DIR && kind != KIND_NWSYNC)
            ==> b == SRC_OTHER,
))]
pub const fn res_source_bucket(kind: i32) -> usize {
    match kind {
        KIND_NONE => SRC_NONE,
        KIND_KEY => SRC_KEY,
        KIND_ERF => SRC_ERF,
        KIND_DIR => SRC_DIR,
        KIND_NWSYNC => SRC_NWSYNC,
        _ => SRC_OTHER,
    }
}

/// Whether `restype` is a texture resource (`DDS`, `TGA`, `PLT`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (rt == RESTYPE_DDS || rt == RESTYPE_TGA || rt == RESTYPE_PLT),
))]
pub const fn is_texture_restype(rt: u16) -> bool {
    rt == RESTYPE_DDS || rt == RESTYPE_TGA || rt == RESTYPE_PLT
}

/// Map a demanded resource's restype to `(Zone, Option<Ev>)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ZONE_DEM_DDS <= r.0 && r.0 <= ZONE_DEM_OTHER,
        match r.1 {
            Some(ev) => EV_DDS_DEMANDS <= ev && ev <= EV_MDL_DEMANDS,
            None => r.0 == ZONE_DEM_OTHER,
        },
        rt == RESTYPE_DDS ==> (r.0 == ZONE_DEM_DDS && r.1 == Some(EV_DDS_DEMANDS)),
        rt == RESTYPE_TGA ==> (r.0 == ZONE_DEM_TGA && r.1 == Some(EV_TGA_DEMANDS)),
        rt == RESTYPE_PLT ==> (r.0 == ZONE_DEM_PLT && r.1 == Some(EV_PLT_DEMANDS)),
        rt == RESTYPE_MDL ==> (r.0 == ZONE_DEM_MDL && r.1 == Some(EV_MDL_DEMANDS)),
        (rt != RESTYPE_DDS && rt != RESTYPE_TGA && rt != RESTYPE_PLT && rt != RESTYPE_MDL)
            ==> (r.0 == ZONE_DEM_OTHER && r.1.is_none()),
))]
pub const fn demand_zone_and_ev(rt: u16) -> (usize, Option<usize>) {
    match rt {
        RESTYPE_DDS => (ZONE_DEM_DDS, Some(EV_DDS_DEMANDS)),
        RESTYPE_TGA => (ZONE_DEM_TGA, Some(EV_TGA_DEMANDS)),
        RESTYPE_PLT => (ZONE_DEM_PLT, Some(EV_PLT_DEMANDS)),
        RESTYPE_MDL => (ZONE_DEM_MDL, Some(EV_MDL_DEMANDS)),
        _ => (ZONE_DEM_OTHER, None),
    }
}

// ---- Verus-verified ModelZones non-overlapping close math ----

/// Compute `(self_tex, parse)` for a closing `ReadSync` frame, guaranteeing
/// `read + self_tex + parse + child == elapsed` whenever no component overflows.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= read && read <= 1_000_000_000_000i64,
        0 <= child && child <= 1_000_000_000_000i64,
        0 <= child_tex && child_tex <= tex_all && tex_all <= 1_000_000_000_000i64,
        0 <= elapsed && elapsed <= 1_000_000_000_000i64,
    ensures
        r.0 == tex_all - child_tex,
        r.1 == elapsed - child - read - r.0,
        read + r.0 + r.1 + child == elapsed,
))]
pub const fn close_frame_math(
    read: i64,
    child: i64,
    child_tex: i64,
    elapsed: i64,
    tex_all: i64,
) -> (i64, i64) {
    let self_tex = tex_all - child_tex;
    let parse = elapsed - child - read - self_tex;
    (self_tex, parse)
}

// ---- Runtime cores ----

pub struct FrameProbeCore {
    frame: Vec<i64>,
    model: Vec<i64>,
    sort: Vec<i64>,
    pub n: usize,
    pub sum: i64,
    pub model_now: i64,
}

impl FrameProbeCore {
    pub fn new() -> Self {
        Self {
            frame: vec![0; FRAME_PROBE_CAP],
            model: vec![0; FRAME_PROBE_CAP],
            sort: vec![0; FRAME_PROBE_CAP],
            n: 0,
            sum: 0,
            model_now: 0,
        }
    }

    pub fn lap(&mut self, t: &mut i64, running: bool, on: bool, now: i64) {
        if !on {
            *t = 0;
            return;
        }
        if *t != 0 {
            self.model_now = self.model_now.saturating_add(now.saturating_sub(*t));
        }
        *t = if running { now } else { 0 };
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn push_frame(&mut self, dt: i64, freq: i64, on: bool) -> Option<FrameProbeReport> {
        if !on {
            self.n = 0;
            self.sum = 0;
            self.model_now = 0;
            return None;
        }
        let n = self.n;
        self.frame[n] = dt;
        self.model[n] = self.model_now;
        let next_n = n + 1;
        self.n = next_n;
        self.sum = self.sum.saturating_add(dt);
        self.model_now = 0;

        let window = FRAME_PROBE_WINDOW_SEC.saturating_mul(freq.max(1));
        if next_n < FRAME_PROBE_CAP && self.sum < window {
            return None;
        }

        self.sort[..next_n].copy_from_slice(&self.frame[..next_n]);
        self.sort[..next_n].sort_unstable();
        let f50 = nearest_rank(&self.sort, next_n, 50);
        let f95 = nearest_rank(&self.sort, next_n, 95);
        let f99 = nearest_rank(&self.sort, next_n, 99);
        let fmax = nearest_rank(&self.sort, next_n, 100);

        self.sort[..next_n].copy_from_slice(&self.model[..next_n]);
        self.sort[..next_n].sort_unstable();
        let m50 = nearest_rank(&self.sort, next_n, 50);
        let m95 = nearest_rank(&self.sort, next_n, 95);
        let m99 = nearest_rank(&self.sort, next_n, 99);
        let mmax = nearest_rank(&self.sort, next_n, 100);

        let sum_ticks = self.sum;
        self.n = 0;
        self.sum = 0;
        Some(FrameProbeReport {
            n: next_n as i32,
            sum_ticks,
            frame_p50: f50,
            frame_p95: f95,
            frame_p99: f99,
            frame_max: fmax,
            model_p50: m50,
            model_p95: m95,
            model_p99: m99,
            model_max: mmax,
        })
    }
}

impl Default for FrameProbeCore {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawStatsEntry {
    pub vdo: usize,
    pub draws: i32,
    pub items: i32,
    pub idx_sum: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawStatsReport {
    pub frames: i32,
    pub draws: i32,
    pub indexed: i32,
    pub bucket_draws: i32,
    pub idx_sum: i64,
    pub group_count: usize,
    pub g_over: i32,
    pub p_over: i32,
    pub top_len: usize,
    pub top: [DrawStatsEntry; DRAW_STATS_TOP_K],
}

pub struct DrawStatsCore {
    frames: i32,
    draws: i32,
    indexed: i32,
    bucket_draws: i32,
    idx_sum: i64,
    g_key: Vec<u64>,
    g_draws: Vec<i32>,
    g_items: Vec<i32>,
    g_idx: Vec<i64>,
    g_vdo: Vec<usize>,
    g_over: i32,
    p_key: Vec<u64>,
    p_over: i32,
}

impl DrawStatsCore {
    pub fn new() -> Self {
        Self {
            frames: 0,
            draws: 0,
            indexed: 0,
            bucket_draws: 0,
            idx_sum: 0,
            g_key: vec![0; DRAW_STATS_GROUPS],
            g_draws: vec![0; DRAW_STATS_GROUPS],
            g_items: vec![0; DRAW_STATS_GROUPS],
            g_idx: vec![0; DRAW_STATS_GROUPS],
            g_vdo: vec![0; DRAW_STATS_GROUPS],
            g_over: 0,
            p_key: vec![0; DRAW_STATS_PAIRS],
            p_over: 0,
        }
    }

    pub fn observe(
        &mut self,
        vdo: usize,
        item: u32,
        in_bucket: bool,
        is_indexed: bool,
        idx_count: i32,
    ) {
        if vdo == 0 {
            return;
        }
        self.draws = self.draws.saturating_add(1);
        if in_bucket {
            self.bucket_draws = self.bucket_draws.saturating_add(1);
        }
        let mut idx = 0i32;
        if is_indexed {
            self.indexed = self.indexed.saturating_add(1);
            idx = idx_count;
            self.idx_sum = self.idx_sum.saturating_add(idx as i64);
        }

        let key = vdo_group_key(vdo as u64);
        let g_base = (key % DRAW_STATS_GROUPS as u64) as usize;
        let mut found_slot: Option<usize> = None;
        let mut probe = 0usize;
        while probe < DRAW_STATS_PROBE_LIMIT {
            let slot = probe_slot(g_base, probe, DRAW_STATS_GROUPS);
            if self.g_key[slot] == key {
                self.g_draws[slot] += 1;
                self.g_idx[slot] += idx as i64;
                found_slot = Some(slot);
                break;
            }
            if self.g_key[slot] == 0 {
                self.g_key[slot] = key;
                self.g_draws[slot] = 1;
                self.g_items[slot] = 0;
                self.g_idx[slot] = idx as i64;
                self.g_vdo[slot] = vdo;
                found_slot = Some(slot);
                break;
            }
            probe += 1;
        }
        let Some(slot) = found_slot else {
            self.g_over = self.g_over.saturating_add(1);
            return;
        };

        let pk = key ^ ((item as u64) << 48) ^ ((item as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let p_base = (pk % DRAW_STATS_PAIRS as u64) as usize;
        let mut p = 0usize;
        while p < DRAW_STATS_PROBE_LIMIT {
            let ps = probe_slot(p_base, p, DRAW_STATS_PAIRS);
            if self.p_key[ps] == pk {
                return;
            }
            if self.p_key[ps] == 0 {
                self.p_key[ps] = pk;
                self.g_items[slot] += 1;
                return;
            }
            p += 1;
        }
        self.p_over = self.p_over.saturating_add(1);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn end_frame(&mut self) -> Option<DrawStatsReport> {
        self.frames = self.frames.saturating_add(1);
        if self.frames < DRAW_STATS_LOG_EVERY || self.draws == 0 {
            return None;
        }
        let mut order: Vec<usize> = Vec::new();
        for i in 0..DRAW_STATS_GROUPS {
            if self.g_key[i] != 0 {
                order.push(i);
            }
        }
        order.sort_by(|&a, &b| self.g_draws[b].cmp(&self.g_draws[a]));

        let mut top = [DrawStatsEntry::default(); DRAW_STATS_TOP_K];
        let top_len = order.len().min(DRAW_STATS_TOP_K);
        for (idx, &slot) in order.iter().take(top_len).enumerate() {
            top[idx] = DrawStatsEntry {
                vdo: self.g_vdo[slot],
                draws: self.g_draws[slot],
                items: self.g_items[slot],
                idx_sum: self.g_idx[slot],
            };
        }

        let report = DrawStatsReport {
            frames: self.frames,
            draws: self.draws,
            indexed: self.indexed,
            bucket_draws: self.bucket_draws,
            idx_sum: self.idx_sum,
            group_count: order.len(),
            g_over: self.g_over,
            p_over: self.p_over,
            top_len,
            top,
        };

        self.frames = 0;
        self.draws = 0;
        self.indexed = 0;
        self.bucket_draws = 0;
        self.idx_sum = 0;
        self.g_over = 0;
        self.p_over = 0;
        self.g_key.fill(0);
        self.p_key.fill(0);
        Some(report)
    }
}

impl Default for DrawStatsCore {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ModelZoneFrame {
    pub t0: i64,
    pub tex0: i64,
    pub child: i64,
    pub child_tex: i64,
    pub read: i64,
    pub ascii: bool,
    pub sniffed: bool,
}

pub struct ModelZonesCore {
    pub counters: ModelZonesSnap,
    pub at_start: ModelZonesSnap,
    pub at_end: ModelZonesSnap,
    pub stack: [ModelZoneFrame; MODEL_ZONES_MAX_DEPTH],
    pub depth: usize,
    pub get_depth: usize,
    pub tile_depth: usize,
    pub find_depth: usize,
}

impl ModelZonesCore {
    pub const fn new() -> Self {
        Self {
            counters: ModelZonesSnap {
                calls: 0,
                hits: 0,
                misses: 0,
                binary: 0,
                ascii: 0,
                tile: 0,
                super_model: 0,
                other: 0,
                read: 0,
                parse: 0,
                ascii_parse: 0,
                tex: 0,
                deep: 0,
            },
            at_start: ModelZonesSnap {
                calls: 0,
                hits: 0,
                misses: 0,
                binary: 0,
                ascii: 0,
                tile: 0,
                super_model: 0,
                other: 0,
                read: 0,
                parse: 0,
                ascii_parse: 0,
                tex: 0,
                deep: 0,
            },
            at_end: ModelZonesSnap {
                calls: 0,
                hits: 0,
                misses: 0,
                binary: 0,
                ascii: 0,
                tile: 0,
                super_model: 0,
                other: 0,
                read: 0,
                parse: 0,
                ascii_parse: 0,
                tex: 0,
                deep: 0,
            },
            stack: [ModelZoneFrame {
                t0: 0,
                tex0: 0,
                child: 0,
                child_tex: 0,
                read: 0,
                ascii: false,
                sniffed: false,
            }; MODEL_ZONES_MAX_DEPTH],
            depth: 0,
            get_depth: 0,
            tile_depth: 0,
            find_depth: 0,
        }
    }

    pub fn close(&mut self, d: usize, elapsed: i64, tex_all: i64) {
        if d >= MODEL_ZONES_MAX_DEPTH {
            return;
        }
        let f = self.stack[d];
        let self_tex = tex_all.wrapping_sub(f.child_tex);
        let parse = elapsed
            .wrapping_sub(f.child)
            .wrapping_sub(f.read)
            .wrapping_sub(self_tex);
        self.counters.read += f.read;
        if self_tex > 0 {
            self.counters.tex += self_tex;
        }
        if parse > 0 {
            self.counters.parse += parse;
            if f.ascii {
                self.counters.ascii_parse += parse;
            }
        }
        if f.sniffed {
            if f.ascii {
                self.counters.ascii += 1;
            } else {
                self.counters.binary += 1;
            }
        }
        if d > 0 {
            self.stack[d - 1].child += elapsed;
            self.stack[d - 1].child_tex += tex_all;
        }
    }

    #[inline]
    pub const fn take(&self) -> ModelZonesSnap {
        self.counters
    }

    #[inline]
    pub fn mark_load_start(&mut self) {
        self.at_start = self.counters;
    }

    #[inline]
    pub fn mark_load_end(&mut self) {
        self.at_end = self.counters;
    }

    #[inline]
    pub const fn snap_delta(a: ModelZonesSnap, b: ModelZonesSnap) -> ModelZonesSnap {
        ModelZonesSnap {
            calls: b.calls - a.calls,
            hits: b.hits - a.hits,
            misses: b.misses - a.misses,
            binary: b.binary - a.binary,
            ascii: b.ascii - a.ascii,
            tile: b.tile - a.tile,
            super_model: b.super_model - a.super_model,
            other: b.other - a.other,
            read: b.read - a.read,
            parse: b.parse - a.parse,
            ascii_parse: b.ascii_parse - a.ascii_parse,
            tex: b.tex - a.tex,
            deep: b.deep - a.deep,
        }
    }
}

impl Default for ModelZonesCore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_probe_oracle_and_window_flush() {
        let twenty = [
            1i64, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 100,
        ];
        assert_eq!(nearest_rank(&twenty, 20, 50), 10);
        assert_eq!(nearest_rank(&twenty, 20, 95), 19);
        assert_eq!(nearest_rank(&twenty, 20, 99), 100);
        assert_eq!(nearest_rank(&twenty, 20, 100), 100);

        let five = [2i64, 4, 6, 8, 1000];
        assert_eq!(nearest_rank(&five, 5, 50), 6);
        assert_eq!(nearest_rank(&five, 5, 95), 1000);
        assert_eq!(nearest_rank(&five, 3, 99), 6);
        assert_eq!(nearest_rank(&five, 0, 50), 0);

        let mut core = FrameProbeCore::new();
        let mut span = 0i64;
        core.lap(&mut span, true, true, 100);
        assert_eq!(span, 100);
        core.lap(&mut span, false, true, 145);
        assert_eq!(span, 0);
        assert_eq!(core.model_now, 45);
        assert!(core.push_frame(1_000_000_000, 1_000_000_000, true).is_none());
        let rep = core
            .push_frame(4_000_000_000, 1_000_000_000, true)
            .expect("window elapsed at 5s");
        assert_eq!(rep.n, 2);
        assert_eq!(rep.frame_p50, 1_000_000_000);
        assert_eq!(rep.frame_max, 4_000_000_000);
        assert_eq!(rep.model_max, 45);
    }

    #[test]
    fn scene_walk_and_res_sources_and_demand() {
        assert_eq!(
            decide_scene_walk(0),
            SceneWalkDecision {
                skip_bsp: 0,
                skip_buckets: 0,
                cadence: 0
            }
        );
        assert_eq!(
            decide_scene_walk(1),
            SceneWalkDecision {
                skip_bsp: 0,
                skip_buckets: 1,
                cadence: 0
            }
        );
        assert_eq!(
            decide_scene_walk(2),
            SceneWalkDecision {
                skip_bsp: 0,
                skip_buckets: 0,
                cadence: 1
            }
        );
        assert_eq!(
            decide_scene_walk(3),
            SceneWalkDecision {
                skip_bsp: 1,
                skip_buckets: 1,
                cadence: 0
            }
        );
        assert!(!should_thin_buckets(8));
        assert!(should_thin_buckets(1));

        assert_eq!(res_source_bucket(KIND_KEY), SRC_KEY);
        assert_eq!(res_source_bucket(KIND_ERF), SRC_ERF);
        assert_eq!(res_source_bucket(KIND_DIR), SRC_DIR);
        assert_eq!(res_source_bucket(KIND_NWSYNC), SRC_NWSYNC);
        assert_eq!(res_source_bucket(KIND_NONE), SRC_NONE);
        assert_eq!(res_source_bucket(4), SRC_OTHER);
        assert_eq!(res_source_bucket(-1), SRC_OTHER);

        assert!(is_texture_restype(RESTYPE_DDS));
        assert!(is_texture_restype(RESTYPE_TGA));
        assert!(is_texture_restype(RESTYPE_PLT));
        assert!(!is_texture_restype(RESTYPE_MDL));
        assert_eq!(demand_zone_and_ev(RESTYPE_MDL), (ZONE_DEM_MDL, Some(EV_MDL_DEMANDS)));
        assert_eq!(demand_zone_and_ev(999), (ZONE_DEM_OTHER, None));
        assert_eq!(ZONE_DEMAND, 43);
        assert_eq!(ZONE_DEM_MDL, 47);
        assert_eq!(ZONE_DEM_OTHER, 48);
        assert_eq!(ZONE_BCN, 54);
    }

    #[test]
    fn draw_stats_and_model_zones_selfcheck_math() {
        let mut ds = DrawStatsCore::new();
        for _ in 0..899 {
            ds.observe(0x1000, 0, true, true, 30);
            ds.observe(0x2000, 0, false, false, 0);
            ds.observe(0x1000, 1, true, true, 60);
            assert!(ds.end_frame().is_none());
        }
        ds.observe(0x1000, 0, true, true, 30);
        let rep = ds.end_frame().expect("log at frame 900");
        assert_eq!(rep.frames, 900);
        assert_eq!(rep.group_count, 2);
        assert_eq!(rep.top_len, 2);
        assert_eq!(rep.top[0].vdo, 0x1000);
        assert_eq!(rep.top[0].items, 2);
        assert_eq!(rep.top[1].vdo, 0x2000);

        let (self_tex, parse) = close_frame_math(30, 40, 5, 100, 25);
        assert_eq!(self_tex, 20);
        assert_eq!(parse, 10);

        let mut mz = ModelZonesCore::new();
        mz.stack[1] = ModelZoneFrame {
            read: 10,
            ascii: true,
            sniffed: true,
            ..Default::default()
        };
        mz.close(1, 40, 5);
        let child_parse = mz.counters.parse;
        assert_eq!(child_parse, 25);

        mz.stack[0].read = 30;
        mz.close(0, 100, 25);
        let outer_parse = mz.counters.parse - child_parse;
        assert_eq!(outer_parse, 10);
        assert_eq!(mz.counters.read, 40);
        assert_eq!(mz.counters.tex, 25);
        assert_eq!(mz.counters.parse, 35);
        assert_eq!(mz.counters.read + mz.counters.parse + mz.counters.tex, 100);
        assert_eq!(mz.counters.ascii_parse, 25);
        assert_eq!(mz.counters.ascii, 1);
        assert_eq!(mz.counters.binary, 0);
    }
}
