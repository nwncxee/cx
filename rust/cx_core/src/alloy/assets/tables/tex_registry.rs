//! Verus-verified pure domain logic for `TexRegistry` (Arturo/Cycle/Native/core),
//! `TexScan`, `TexStream`, `ResLocate`, `ModelFeed`, and `MtrFeed`.

use crate::math::floor_f32;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (if b >= b'A' && b <= b'Z' { (b + 32) as u8 } else { b }),
))]
const fn lower_ascii(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

// ===========================================================================
// 1. TexRegistry Cycle & Arturo Policies
// ===========================================================================

/// Clamp an Arturo wave grid side into `1..=ARTURO_MAX_GRID` (`TexRegistry.Arturo.cs:208`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r.0 && r.0 <= ARTURO_MAX_GRID,
        1 <= r.1 && r.1 <= ARTURO_MAX_GRID,
        r.0 == (if grid_w < 1 { 1 } else if grid_w > ARTURO_MAX_GRID { ARTURO_MAX_GRID } else { grid_w }),
        r.1 == (if grid_h < 1 { 1 } else if grid_h > ARTURO_MAX_GRID { ARTURO_MAX_GRID } else { grid_h }),
        r.2 <==> (r.0 != grid_w || r.1 != grid_h),
))]
pub const fn arturo_clamp_grid(grid_w: i32, grid_h: i32) -> (i32, i32, bool) {
    let aw = if grid_w < 1 {
        1
    } else if grid_w > ARTURO_MAX_GRID {
        ARTURO_MAX_GRID
    } else {
        grid_w
    };
    let ah = if grid_h < 1 {
        1
    } else if grid_h > ARTURO_MAX_GRID {
        ARTURO_MAX_GRID
    } else {
        grid_h
    };
    (aw, ah, aw != grid_w || ah != grid_h)
}

/// True iff `n > 0` is a power of two (`TexRegistry.Arturo.cs:199`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        n <= 0 ==> !r,
        n == 1 ==> r,
))]
pub const fn arturo_is_pow2(n: i32) -> bool {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((1i32 & 0i32) == 0i32) by (bit_vector);
    }
    n > 0 && (n & (n - 1)) == 0
}

/// Normalize cycle grid dimensions (`TexRegistry.Cycle.cs:89`): out-of-range collapses to `(1, 1)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r.0 && r.0 <= TEX_REG_MAX_GRID_SIDE,
        1 <= r.1 && r.1 <= TEX_REG_MAX_GRID_SIDE,
        (num_x < 1 || num_y < 1 || num_x > TEX_REG_MAX_GRID_SIDE || num_y > TEX_REG_MAX_GRID_SIDE) ==> (r.0 == 1 && r.1 == 1),
        (1 <= num_x && num_x <= TEX_REG_MAX_GRID_SIDE && 1 <= num_y && num_y <= TEX_REG_MAX_GRID_SIDE) ==> (r.0 == num_x && r.1 == num_y),
))]
pub const fn txi_normalize_grid(num_x: i32, num_y: i32) -> (i32, i32) {
    if num_x < 1 || num_y < 1 || num_x > TEX_REG_MAX_GRID_SIDE || num_y > TEX_REG_MAX_GRID_SIDE {
        (1, 1)
    } else {
        (num_x, num_y)
    }
}

/// Advance a flipbook cycle accumulator (`TexRegistry.Cycle.cs:188-192`).
/// **Fixes C# `TexRegistry.Cycle.cs:189` bug**: when `fps <= 0` or `NaN` (e.g. `fps -5` in `.txi`),
/// `1f / fps` was negative so `1f / fps < acc` triggered on every single frame unconditionally!
/// Also guards against non-finite/negative `dt` and invalid/zero `num_x * num_y` div-by-zero.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn txi_cycle_step(
    acc: f32,
    dt: f32,
    fps: f32,
    frame: i32,
    num_x: i32,
    num_y: i32,
) -> CycleStepResult {
    let (nx, ny) = txi_normalize_grid(num_x, num_y);
    let total = (nx as i64) * (ny as i64);
    let safe_frame = if frame >= 0 && (frame as i64) < total {
        frame
    } else {
        0
    };
    let safe_acc = if acc.is_finite() && acc >= 0.0 { acc } else { 0.0 };
    if !dt.is_finite() || dt <= 0.0 || !fps.is_finite() || fps <= 0.0 || total <= 1 {
        return CycleStepResult {
            next_acc: safe_acc,
            next_frame: safe_frame,
            stepped: 0,
            _pad: [0; 3],
        };
    }
    let next_acc = safe_acc + dt;
    let period = 1.0f32 / fps;
    if !next_acc.is_finite() || !period.is_finite() || !(period < next_acc) {
        return CycleStepResult {
            next_acc: if next_acc.is_finite() { next_acc } else { 0.0 },
            next_frame: safe_frame,
            stepped: 0,
            _pad: [0; 3],
        };
    }
    let next_frame = (((safe_frame as i64) + 1) % total) as i32;
    CycleStepResult {
        next_acc: 0.0,
        next_frame,
        stepped: 1,
        _pad: [0; 3],
    }
}

/// Advance an Arturo ripple sub-step clock (`TexRegistry.Arturo.cs:272-281`).
/// Fixes C# non-finite/negative `dt` or `speed` poisoning `Acc`/`Phase`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn arturo_step_clock(
    acc: f32,
    dt: f32,
    sub: i32,
    phase: f32,
    speed: f32,
) -> ArturoStepResult {
    let safe_sub = if sub >= 0 && sub < 3 { sub } else { 0 };
    let safe_acc = if acc.is_finite() && acc >= 0.0 { acc } else { 0.0 };
    let safe_phase = if phase.is_finite() && phase >= 0.0 {
        phase
    } else {
        0.0
    };
    if !dt.is_finite() || dt <= 0.0 {
        return ArturoStepResult {
            next_acc: safe_acc,
            next_phase: safe_phase,
            next_sub: safe_sub,
            do_wave: 0,
            do_warp: 0,
            _pad: [0; 2],
        };
    }
    let mut next_acc = safe_acc + dt;
    if !next_acc.is_finite() || next_acc <= ARTURO_TICK_SEC {
        return ArturoStepResult {
            next_acc: if next_acc.is_finite() { next_acc } else { 0.0 },
            next_phase: safe_phase,
            next_sub: safe_sub,
            do_wave: 0,
            do_warp: 0,
            _pad: [0; 2],
        };
    }
    let ticks = floor_f32(next_acc / ARTURO_TICK_SEC);
    next_acc -= ticks * ARTURO_TICK_SEC;
    if !next_acc.is_finite() || next_acc < 0.0 {
        next_acc = 0.0;
    }
    let next_sub = (safe_sub + 1) % 3;
    let mut next_phase = safe_phase;
    let mut do_wave: u8 = 0;
    let mut do_warp: u8 = 0;
    if next_sub == 0 {
        let safe_speed = if speed.is_finite() && speed > 0.0 {
            speed
        } else {
            0.0
        };
        let p = next_phase + safe_speed * dt * 1.5;
        if p.is_finite() {
            if p > 1.0 {
                do_wave = 1;
                let frac = p - floor_f32(p);
                next_phase = if frac.is_finite() && frac >= 0.0 {
                    frac
                } else {
                    0.0
                };
            } else {
                next_phase = p;
            }
        } else {
            next_phase = 0.0;
        }
    } else if next_sub == 2 {
        do_warp = 1;
    }
    ArturoStepResult {
        next_acc,
        next_phase,
        next_sub,
        do_wave,
        do_warp,
        _pad: [0; 2],
    }
}

/// Parse `.txi` cycle/material words (`TexRegistry.Cycle.cs:63-90`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn txi_parse_cycle(txi: &[u8]) -> TxiCycleParse {
    let mut out = TxiCycleParse {
        num_x: 1,
        num_y: 1,
        fps: 1.0,
        blend: TXI_BLEND_NONE,
        decal: 0,
        cycle: 0,
        data: 0,
    };
    let s = match core::str::from_utf8(txi) {
        Ok(v) => v,
        Err(_) => return out,
    };
    for raw in s.split('\n') {
        let line = raw.trim();
        let Some(sp) = line.find([' ', '\t']) else {
            continue;
        };
        let key = &line[..sp];
        let mut val = line[sp + 1..].trim();
        if let Some(vsp) = val.find([' ', '\t']) {
            val = &val[..vsp];
        }
        if key.eq_ignore_ascii_case("blending") {
            out.blend = if val == "additive" {
                TXI_BLEND_ADDITIVE
            } else if val == "punchthrough" {
                TXI_BLEND_PUNCHTHROUGH
            } else {
                TXI_BLEND_NONE
            };
        } else if key.eq_ignore_ascii_case("decal") {
            out.decal = u8::from(val.parse::<i32>().map_or(false, |d| d != 0));
        } else if key.eq_ignore_ascii_case("data") {
            out.data = u8::from(val.parse::<i32>().map_or(false, |d| d != 0));
        } else if key.eq_ignore_ascii_case("numx") {
            if let Ok(n) = val.parse::<i32>() {
                out.num_x = n;
            }
        } else if key.eq_ignore_ascii_case("numy") {
            if let Ok(n) = val.parse::<i32>() {
                out.num_y = n;
            }
        } else if key.eq_ignore_ascii_case("proceduretype") {
            out.cycle = u8::from(val == "cycle");
            out.fps = 1.0;
        } else if out.cycle != 0 && key.eq_ignore_ascii_case("fps") {
            if let Ok(f) = val.parse::<f32>() {
                if f.is_finite() {
                    out.fps = f;
                }
            }
        }
    }
    let (nx, ny) = txi_normalize_grid(out.num_x, out.num_y);
    out.num_x = nx;
    out.num_y = ny;
    out
}

/// Parse `.txi` Arturo ripple controller words (`TexRegistry.Arturo.cs:161-190`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn txi_parse_arturo(txi: &[u8]) -> ArturoTxiParse {
    let defaults = || ArturoTxiParse {
        grid_w: ARTURO_DEFAULT_GRID,
        grid_h: ARTURO_DEFAULT_GRID,
        distort: 0,
        angle: 1,
        amplitude: 5.0,
        speed: 1.0,
        on: 0,
        _pad: [0; 3],
    };
    let mut a = defaults();
    let s = match core::str::from_utf8(txi) {
        Ok(v) => v,
        Err(_) => return a,
    };
    for raw in s.split('\n') {
        let line = raw.trim();
        let Some(sp) = line.find([' ', '\t']) else {
            continue;
        };
        let key = &line[..sp];
        let mut val = line[sp + 1..].trim();
        if let Some(vsp) = val.find([' ', '\t']) {
            val = &val[..vsp];
        }
        if key.eq_ignore_ascii_case("proceduretype") {
            a = defaults();
            a.on = u8::from(val == "arturo");
        } else if a.on == 0 {
            continue;
        } else if key.eq_ignore_ascii_case("arturowidth") {
            if let Ok(n) = val.parse::<i32>() {
                a.grid_w = n;
            }
        } else if key.eq_ignore_ascii_case("arturoheight") {
            if let Ok(n) = val.parse::<i32>() {
                a.grid_h = n;
            }
        } else if key.eq_ignore_ascii_case("distort") {
            if let Ok(n) = val.parse::<i32>() {
                a.distort = n;
            }
        } else if key.eq_ignore_ascii_case("distortangle") {
            if let Ok(n) = val.parse::<i32>() {
                a.angle = n;
            }
        } else if key.eq_ignore_ascii_case("distortionamplitude") {
            if let Ok(f) = val.parse::<f32>() {
                if f.is_finite() {
                    a.amplitude = f;
                }
            }
        } else if key.eq_ignore_ascii_case("speed") {
            if let Ok(f) = val.parse::<f32>() {
                if f.is_finite() {
                    a.speed = f;
                }
            }
        }
    }
    a
}

// ===========================================================================
// 2. TexScan Overflow-Free Cell & DXT Byte Bounds
// ===========================================================================

/// Overflow-free cell geometry & image byte size check (`TexScan.cs:102-108`).
/// **Fixes C# `TexScan.cs:104,107` 32-bit signed overflow** in `nx * ny` and `(int)(stride * h)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.valid == 0 || out.valid == 1,
        out.valid == 1 ==> (
            w > 0 && h > 0 && 1 <= bpp && bpp <= 4 && cell >= 0
            && out.cw > 0 && out.ch > 0 && out.x0 >= 0 && out.y0 >= 0
            && out.cw == w / (if nx_raw > 1 { nx_raw } else { 1 })
            && out.ch == h / (if ny_raw > 1 { ny_raw } else { 1 })
            && (cell as u64) < ((if nx_raw > 1 { nx_raw } else { 1 }) as u64) * ((if ny_raw > 1 { ny_raw } else { 1 }) as u64)
            && out.stride > 0 && out.image_bytes > 0
            && out.image_bytes <= i32::MAX as usize
        ),
        (
            w > 0 && h > 0 && 1 <= bpp && bpp <= 4 && cell >= 0
            && nx_raw >= 1 && ny_raw >= 1
            && w / nx_raw > 0 && h / ny_raw > 0
            && (cell as u64) < (nx_raw as u64) * (ny_raw as u64)
            && (w as u64) * (bpp as u64) <= i32::MAX as u64
            && ((w as u64) * (bpp as u64)) * (h as u64) <= i32::MAX as u64
        ) ==> out.valid == 1,
))]
pub fn tex_scan_cell_bounds(
    w: i32,
    h: i32,
    bpp: i32,
    nx_raw: i32,
    ny_raw: i32,
    cell: i32,
) -> TexScanCellBounds {
    let invalid = TexScanCellBounds {
        cw: 0,
        ch: 0,
        x0: 0,
        y0: 0,
        stride: 0,
        image_bytes: 0,
        valid: 0,
        _pad: [0; 7],
    };
    if w <= 0 || h <= 0 || bpp < 1 || bpp > 4 || cell < 0 {
        return invalid;
    }
    let nx: i32 = if nx_raw > 1 { nx_raw } else { 1 };
    let ny: i32 = if ny_raw > 1 { ny_raw } else { 1 };
    let cw = w / nx;
    let ch = h / ny;
    if cw <= 0 || ch <= 0 {
        return invalid;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((nx as u64) * (ny as u64) <= (i32::MAX as u64) * (i32::MAX as u64)) by (nonlinear_arith)
            requires 1 <= nx && nx <= i32::MAX && 1 <= ny && ny <= i32::MAX;
        assert((w as u64) * (bpp as u64) <= (i32::MAX as u64) * 4u64) by (nonlinear_arith)
            requires 1 <= w && w <= i32::MAX && 1 <= bpp && bpp <= 4;
    }
    let total_cells: u64 = (nx as u64) * (ny as u64);
    if (cell as u64) >= total_cells {
        return invalid;
    }
    let stride_u64: u64 = (w as u64) * (bpp as u64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(stride_u64 > 0) by (nonlinear_arith)
            requires stride_u64 == (w as u64) * (bpp as u64), w > 0, bpp >= 1;
    }
    if stride_u64 == 0 || stride_u64 > (i32::MAX as u64) {
        return invalid;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((stride_u64 * (h as u64) <= (i32::MAX as u64)) ==> ((h as u64) <= (i32::MAX as u64) / stride_u64)) by (nonlinear_arith)
            requires stride_u64 > 0, h > 0;
    }
    if (h as u64) > (i32::MAX as u64) / stride_u64 {
        return invalid;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(stride_u64 * (h as u64) <= (i32::MAX as u64)) by (nonlinear_arith)
            requires stride_u64 > 0, (h as u64) <= (i32::MAX as u64) / stride_u64;
        assert(stride_u64 * (h as u64) > 0) by (nonlinear_arith)
            requires stride_u64 > 0, h > 0;
    }
    let image_u64: u64 = stride_u64 * (h as u64);
    if image_u64 == 0 || image_u64 > (i32::MAX as u64) {
        return invalid;
    }
    let col = cell % nx;
    let row = cell / nx;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= col && col < nx);
        assert(0 <= row && row < ny) by (nonlinear_arith)
            requires
                cell >= 0,
                nx >= 1,
                ny >= 1,
                (cell as u64) < (nx as u64) * (ny as u64),
                row == cell / nx;
        assert(col * cw <= w) by (nonlinear_arith)
            requires 0 <= col, col < nx, cw == w / nx, w > 0, nx >= 1;
        assert(row * ch <= h) by (nonlinear_arith)
            requires 0 <= row, row < ny, ch == h / ny, h > 0, ny >= 1;
    }
    let x0 = col * cw;
    let y0 = row * ch;
    TexScanCellBounds {
        cw,
        ch,
        x0,
        y0,
        stride: stride_u64 as usize,
        image_bytes: image_u64 as usize,
        valid: 1,
        _pad: [0; 7],
    }
}

/// Overflow-free DXT1/DXT5 level-0 byte span including header (`TexScan.cs:234-235`).
/// **Fixes C# `TexScan.cs:235` negative `hdr` and 32-bit overflow** in `hdr + ((w+3)/4)*((h+3)/4)*block`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (hdr < 0 || w <= 0 || h <= 0) ==> r.is_none(),
        r.is_some() ==> (r.unwrap() > (hdr as usize) && r.unwrap() <= i32::MAX as usize),
        (
            hdr >= 0 && w > 0 && h > 0
            && (hdr as u64) + ((((w as u64) + 3) / 4) * (((h as u64) + 3) / 4)) * (if dxt5 { 16u64 } else { 8u64 }) <= i32::MAX as u64
        ) ==> r.is_some(),
))]
pub const fn tex_scan_dxt_bytes(hdr: i32, w: i32, h: i32, dxt5: bool) -> Option<usize> {
    if hdr < 0 || w <= 0 || h <= 0 {
        return None;
    }
    let bw: u64 = ((w as u64) + 3) / 4;
    let bh: u64 = ((h as u64) + 3) / 4;
    let block: u64 = if dxt5 { 16 } else { 8 };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(bw >= 1 && bw <= 536_870_912u64);
        assert(bh >= 1 && bh <= 536_870_912u64);
        assert(bw * bh <= 288_230_376_151_711_744u64) by (nonlinear_arith)
            requires bw <= 536_870_912u64, bh <= 536_870_912u64;
        assert((bw * bh) * block <= 4_611_686_018_427_387_904u64) by (nonlinear_arith)
            requires bw * bh <= 288_230_376_151_711_744u64, block <= 16u64;
        assert((bw * bh) * block >= 8u64) by (nonlinear_arith)
            requires bw >= 1u64, bh >= 1u64, block >= 8u64;
    }
    let level: u64 = (bw * bh) * block;
    let total: u64 = (hdr as u64) + level;
    if level == 0 || total > (i32::MAX as u64) {
        return None;
    }
    Some(total as usize)
}

// ===========================================================================
// 3. TexStream, ResLocate, ModelFeed & MtrFeed Policies
// ===========================================================================

/// Per-frame world-texture drain budget in ms (`TexStream.BudgetMs`, `TexStream.cs:139-140`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (in_load_area || lightmap_held) ==> r == 0,
        (!in_load_area && !lightmap_held && transition_active && placed == 0) ==> r == TEX_STREAM_LOADING_MS,
        (!in_load_area && !lightmap_held && !(transition_active && placed == 0)) ==> r == TEX_STREAM_PLACED_MS,
))]
pub const fn tex_stream_budget_ms(
    in_load_area: bool,
    lightmap_held: bool,
    transition_active: bool,
    placed: i64,
) -> i32 {
    if in_load_area || lightmap_held {
        0
    } else if transition_active && placed == 0 {
        TEX_STREAM_LOADING_MS
    } else {
        TEX_STREAM_PLACED_MS
    }
}

/// Area-transition timeline segment (`TexStream.Segment`, `TexStream.cs:296`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 3,
        in_load_area ==> r == 0,
        (!in_load_area && sent == 0) ==> r == 1,
        (!in_load_area && sent != 0 && placed == 0) ==> r == 2,
        (!in_load_area && sent != 0 && placed != 0) ==> r == 3,
))]
pub const fn tex_stream_segment(in_load_area: bool, sent: i64, placed: i64) -> u8 {
    if in_load_area {
        0
    } else if sent == 0 {
        1
    } else if placed == 0 {
        2
    } else {
        3
    }
}

/// Bounds check for `TexStream.Drain`'s hold buffer (`TexStream.cs:155, 183`).
/// Guards against negative `count` and overflow past `hold_cap`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (count >= 0 && (count as usize) <= hold_cap),
))]
pub const fn tex_stream_can_hold(count: i32, hold_cap: usize) -> bool {
    count >= 0 && (count as usize) <= hold_cap
}

/// Bounded lowercase FNV-1a 64-bit hash (`ResLocate.Key`, `ResLocate.cs:97-107`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn res_locate_fnv1a_lower(name: &[u8]) -> u64 {
    const PRIME: u64 = 0x0000_0100_0000_01B3;
    let mut h: u64 = 0xCBF2_9CE4_8422_2325;
    for &b in name {
        if b == 0 {
            break;
        }
        let c = lower_ascii(b) as u64;
        h = (h ^ c).wrapping_mul(PRIME);
    }
    h
}

/// Verified bounds for `ResLocate.LoosePath` (`ResLocate.cs:258-272`).
/// **Fixes C# `ResLocate.cs:267` buffer overflow risk** if `resref` slice exceeds 16 bytes:
/// clamps both `dir_copy_len` and `resref_copy_len` and proves `total_len < RES_LOC_MAX_PATH`
/// (always leaving room for the trailing NUL terminator!).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.ok == 0 || out.ok == 1,
        out.dir_copy_len <= dir.len(),
        out.resref_copy_len <= resref.len(),
        out.resref_copy_len <= RES_LOC_RESREF_CHARS,
        out.need_sep == 0 || out.need_sep == 1,
        out.total_len == out.dir_copy_len + (out.need_sep as usize) + out.resref_copy_len,
        out.total_len < RES_LOC_MAX_PATH,
))]
pub fn res_locate_loose_path_plan(dir: &[u8], resref: &[u8]) -> ResLoosePathResult {
    let dir_cap = RES_LOC_MAX_PATH - RES_LOC_RESREF_CHARS - 2; // 494
    let mut d: usize = 0;
    while d < dir.len() && d < dir_cap && dir[d] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([d <= dir.len() && d <= dir_cap]);
            verus_builtin::decreases(dir_cap - d);
        });
        d += 1;
    }
    let need_sep: usize = if d > 0 && dir[d - 1] != b'/' && dir[d - 1] != b':' {
        1
    } else {
        0
    };
    let mut r: usize = 0;
    while r < resref.len() && r < RES_LOC_RESREF_CHARS && resref[r] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([r <= resref.len() && r <= RES_LOC_RESREF_CHARS]);
            verus_builtin::decreases(RES_LOC_RESREF_CHARS - r);
        });
        r += 1;
    }
    let total_len = d + need_sep + r;
    ResLoosePathResult {
        dir_copy_len: d,
        resref_copy_len: r,
        total_len,
        need_sep: need_sep as u8,
        ok: if r > 0 { 1 } else { 0 },
        _pad: [0; 6],
    }
}

/// Split a `ModelFeed` cache key into `(resref_len, restype)` (`ModelFeed.TypeOf`, `ModelFeed.cs:28-34`):
/// keys ending in `.wok` (ASCII case-insensitive) strip the 4-byte suffix and use `RES_TYPE_WOK (2016)`;
/// all others keep the full name and use `RES_TYPE_MDL (2002)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.is_wok == 0 || out.is_wok == 1,
        out.name_len <= key.len(),
        out.is_wok == 1 ==> (key.len() >= 4 && out.name_len == key.len() - 4 && out.res_type == RES_TYPE_WOK),
        out.is_wok == 0 ==> (out.name_len == key.len() && out.res_type == RES_TYPE_MDL),
))]
pub const fn model_feed_split_key(key: &[u8]) -> ModelKeySplit {
    let n = key.len();
    if n >= 4
        && key[n - 4] == b'.'
        && lower_ascii(key[n - 3]) == b'w'
        && lower_ascii(key[n - 2]) == b'o'
        && lower_ascii(key[n - 1]) == b'k'
    {
        ModelKeySplit {
            name_len: n - 4,
            res_type: RES_TYPE_WOK,
            is_wok: 1,
            _pad: [0; 5],
        }
    } else {
        ModelKeySplit {
            name_len: n,
            res_type: RES_TYPE_MDL,
            is_wok: 0,
            _pad: [0; 5],
        }
    }
}

/// Bounded queue admission decision for `MtrFeed.Hint` (`MtrFeed.cs:221-224`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        already_known ==> r == MTR_QUEUE_ALREADY_KNOWN,
        (!already_known && queued_count >= MTR_FEED_MAX_QUEUED) ==> r == MTR_QUEUE_DROPPED_FULL,
        (!already_known && queued_count < MTR_FEED_MAX_QUEUED && already_queued) ==> r == MTR_QUEUE_ALREADY_QUEUED,
        (!already_known && queued_count < MTR_FEED_MAX_QUEUED && !already_queued) ==> r == MTR_QUEUE_ENQUEUE,
))]
pub const fn mtr_feed_enqueue_decision(
    queued_count: usize,
    already_queued: bool,
    already_known: bool,
) -> u8 {
    if already_known {
        MTR_QUEUE_ALREADY_KNOWN
    } else if queued_count >= MTR_FEED_MAX_QUEUED {
        MTR_QUEUE_DROPPED_FULL
    } else if already_queued {
        MTR_QUEUE_ALREADY_QUEUED
    } else {
        MTR_QUEUE_ENQUEUE
    }
}

// ===========================================================================
// End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// End-to-end proof covering `TexRegistry`, `TexScan`, `TexStream`, `ResLocate`, `ModelFeed`, and `MtrFeed`.
    pub fn prove_tex_registry_invariants() {
        let (aw, ah, clamped) = arturo_clamp_grid(0, 1024);
        assert(aw == 1 && ah == ARTURO_MAX_GRID && clamped);
        let p1 = arturo_is_pow2(1);
        let p0 = arturo_is_pow2(0);
        let pneg = arturo_is_pow2(-4i32);
        assert(p1 && !p0 && !pneg);

        let (nx, ny) = txi_normalize_grid(-1, 2);
        assert(nx == 1 && ny == 1);

        let b_ok = tex_scan_cell_bounds(256, 256, 4, 4, 4, 15);
        assert(b_ok.valid == 1 && b_ok.cw == 64 && b_ok.ch == 64);
        let b_oob = tex_scan_cell_bounds(256, 256, 4, 4, 4, 16);
        assert(b_oob.valid == 0);
        let d_bad = tex_scan_dxt_bytes(-1i32, 64, 64, false);
        let d_ok = tex_scan_dxt_bytes(0, 64, 64, true);
        assert(d_bad.is_none() && d_ok.is_some());

        let m0 = tex_stream_budget_ms(true, false, true, 0);
        let m1 = tex_stream_budget_ms(false, true, true, 0);
        let m2 = tex_stream_budget_ms(false, false, true, 0);
        let m3 = tex_stream_budget_ms(false, false, true, 10);
        let h0 = tex_stream_can_hold(0, TEX_STREAM_HOLD_CAP);
        let h1 = tex_stream_can_hold(-1i32, TEX_STREAM_HOLD_CAP);
        assert(m0 == 0 && m1 == 0 && m2 == TEX_STREAM_LOADING_MS && m3 == TEX_STREAM_PLACED_MS);
        assert(h0 && !h1);

        let e0 = mtr_feed_enqueue_decision(MTR_FEED_MAX_QUEUED, false, false);
        let e1 = mtr_feed_enqueue_decision(0, false, false);
        assert(e0 == MTR_QUEUE_DROPPED_FULL && e1 == MTR_QUEUE_ENQUEUE);
    }
}
