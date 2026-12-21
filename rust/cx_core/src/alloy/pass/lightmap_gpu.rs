//! The lightmap bake's GPU-side integer decisions (`cx_alloy::lightmap` records the bake; this is what it decides
//! with): what the scratch costs, whether a landed cell lies inside the band the block images hold, the encoder's
//! dispatch grid and the readback buffer's size. Verus-specified; the CPU half's state machines are
//! [`super::lighting::lightmap_bake`].

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// A page's side in texels (C# `LightmapBake.PageSize`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAGE: i32 = 4096;

/// The texel block the pages compress by (C# `LightmapBake.Block`): BC6H and BC7 are 4x4.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK: i32 = 4;

/// The encoder's workgroup side, `cx_bakeenc`'s `local_size_x/y` (C# `LightmapBake.EncGroup`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENC_GROUP: i32 = 8;

/// Columns the half scratch holds (C# `LightmapBake.HalfCols`): half the page and the gutters of the largest
/// rect's cell, so every rect fits one band.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HALF_COLS: i32 = 2064;

/// The smallest readback buffer made (16 MiB), so pages of different unions reuse one.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const READ_FLOOR: i64 = 16_777_216;

/// Is `cols` a scratch width the bake makes: a whole number of blocks, at most a page.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (cols > 0 && cols <= 4096 && cols % 4 == 0),
))]
pub fn scratch_cols_ok(cols: i32) -> bool {
    cols > 0 && cols <= PAGE && cols % BLOCK == 0
}

/// Device bytes a scratch `cols` wide takes (C# `LightmapBake.ScratchBytes`): three RGBA16F planes and a D16 depth
/// a page tall, and two RGBA32UI block images of a texel a block. 0 for a width [`scratch_cols_ok`] refuses.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !(cols > 0 && cols <= 4096 && cols % 4 == 0) ==> r == 0,
        (cols > 0 && cols <= 4096 && cols % 4 == 0) ==> (
            r as int == (cols as int) * 4096 * 26 + 2 * ((cols as int) / 4) * 1024 * 16
            && r > 0
        ),
))]
pub fn scratch_bytes(cols: i32) -> i64 {
    if !scratch_cols_ok(cols) {
        return 0;
    }
    let c = cols as i64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(c * 106_496 <= 4096 * 106_496 && c * 106_496 > 0) by (nonlinear_arith)
            requires 1 <= c <= 4096;
        assert((c / 4) * 32_768 <= 1024 * 32_768 && (c / 4) * 32_768 >= 0) by (nonlinear_arith)
            requires 1 <= c <= 4096;
    }
    c * 106_496 + (c / 4) * 32_768
}

/// Workgroups covering `n` blocks along one side of an encode band, [`ENC_GROUP`] to a group; 0 for none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        n <= 0 ==> r == 0,
        n > 0 ==> (r > 0 && r * 8 >= n && (r - 1) * 8 < n),
))]
pub fn enc_groups(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    n / ENC_GROUP + if n % ENC_GROUP == 0 { 0 } else { 1 }
}

/// Does a landed cell at (`cx`, `cy`) of `cw` x `ch` texels lie whole inside the block images of a band whose
/// column 0 is page column `band_x`, `cols` wide: whole blocks, on the page, and inside the band. A cell outside
/// would copy blocks another band encoded (or none), so it is not copied.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (
        cx >= 0 && cy >= 0 && cw > 0 && ch > 0 && band_x >= 0 && cols > 0
        && cx <= 4096 && cy <= 4096 && cw <= 4096 && ch <= 4096 && band_x <= 4096 && cols <= 4096
        && cx % 4 == 0 && cy % 4 == 0 && cw % 4 == 0 && ch % 4 == 0 && band_x % 4 == 0
        && cx >= band_x && cx + cw <= band_x + cols && cx + cw <= 4096 && cy + ch <= 4096
    ),
))]
pub fn cell_in_band(cx: i32, cy: i32, cw: i32, ch: i32, band_x: i32, cols: i32) -> bool {
    if cx < 0 || cy < 0 || cw <= 0 || ch <= 0 || band_x < 0 || cols <= 0 {
        return false;
    }
    if cx > PAGE || cy > PAGE || cw > PAGE || ch > PAGE || band_x > PAGE || cols > PAGE {
        return false;
    }
    cx % BLOCK == 0
        && cy % BLOCK == 0
        && cw % BLOCK == 0
        && ch % BLOCK == 0
        && band_x % BLOCK == 0
        && cx >= band_x
        && cx + cw <= band_x + cols
        && cx + cw <= PAGE
        && cy + ch <= PAGE
}

/// The readback buffer's size for a copy of `need` bytes when one of `held` bytes exists (0: none): the one held
/// while it is large enough, else `need` and never under [`READ_FLOOR`]. 0 for nothing to copy.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        need <= 0 ==> r == 0,
        need > 0 && held >= need ==> r == held,
        need > 0 && held < need ==> (r >= need && r >= 16_777_216 && (r == need || r == 16_777_216)),
))]
pub fn read_bytes(need: i64, held: i64) -> i64 {
    if need <= 0 {
        0
    } else if held >= need {
        held
    } else if need > READ_FLOOR {
        need
    } else {
        READ_FLOOR
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scratch_costs_what_the_shim_counted() {
        // C# ScratchBytes(cols): cols * PageSize * (3 * 8 + 2) + 2 * (cols / Block) * (PageSize / Block) * 16
        for cols in [HALF_COLS, PAGE, 4, 8] {
            let c = i64::from(cols);
            assert_eq!(scratch_bytes(cols), c * 4096 * 26 + 2 * (c / 4) * 1024 * 16);
        }
        assert_eq!(scratch_bytes(PAGE) >> 20, 448);
        assert_eq!(scratch_bytes(0), 0);
        assert_eq!(scratch_bytes(4097), 0);
        assert_eq!(scratch_bytes(6), 0);
        assert!(scratch_cols_ok(HALF_COLS));
    }

    #[test]
    fn a_band_takes_its_groups() {
        assert_eq!(enc_groups(1024 / 32), 4);
        assert_eq!(enc_groups(9), 2);
        assert_eq!(enc_groups(0), 0);
        assert_eq!(enc_groups(-1), 0);
    }

    #[test]
    fn a_cell_copies_only_from_inside_its_band() {
        assert!(cell_in_band(64, 128, 32, 16, 0, PAGE));
        assert!(cell_in_band(2048, 0, 16, 16, 2032, HALF_COLS));
        // left of the band, past its columns, off the page, not whole blocks
        assert!(!cell_in_band(2028, 0, 16, 16, 2032, HALF_COLS));
        assert!(!cell_in_band(4080, 0, 32, 16, 2032, HALF_COLS));
        assert!(!cell_in_band(0, 4088, 16, 16, 0, PAGE));
        assert!(!cell_in_band(2, 0, 16, 16, 0, PAGE));
        assert!(!cell_in_band(0, 0, 0, 16, 0, PAGE));
        assert!(!cell_in_band(i32::MAX, 0, 16, 16, 0, PAGE));
    }

    #[test]
    fn the_readback_buffer_is_kept_while_it_holds_the_copy() {
        assert_eq!(read_bytes(1 << 20, 0), READ_FLOOR);
        assert_eq!(read_bytes(1 << 20, READ_FLOOR), READ_FLOOR);
        assert_eq!(read_bytes(48 << 20, READ_FLOOR), 48 << 20);
        assert_eq!(read_bytes(0, READ_FLOOR), 0);
    }
}
