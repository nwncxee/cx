use alloc::vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAGE_SIZE: i32 = 4096;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PAGES: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUTTER: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAGE_MIB: i64 = 48;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VRAM_RESERVE_MIB: i64 = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_AREA_HALVE: i32 = 4;

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn spec_cell(n: int) -> int {
        ((n + 2 * (GUTTER as int) + (BLOCK as int) - 1) / (BLOCK as int)) * (BLOCK as int)
    }

    pub open spec fn spec_halve_divisor(h: int) -> int
        decreases h,
    {
        if h <= 0 {
            1
        } else {
            4 * spec_halve_divisor(h - 1)
        }
    }
}

/// Side of a rect's block-aligned cell: the rect plus a 2-texel gutter on each side, rounded up
/// to a multiple of `BLOCK` (4).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= n <= PAGE_SIZE - 2 * GUTTER,
    ensures
        r as int == spec_cell(n as int),
        r >= n + 2 * GUTTER,
        r < n + 2 * GUTTER + BLOCK,
        r % BLOCK == 0,
        r >= BLOCK,
        r <= PAGE_SIZE,
))]
pub fn cell(n: i32) -> i32 {
    ((n + 2 * GUTTER + BLOCK - 1) / BLOCK) * BLOCK
}

#[cfg(verus_keep_ghost)]
verus! {
    /// MiB of video memory the pool's pages may take: `vram_mib`, at most a quarter of the card, and what the free
    /// memory and the bake's own leave past the reserve.
    pub open spec fn spec_pool_mib(vram_mib: int, total_mib: int, free_mib: int, own_mib: int) -> int {
        let quarter = if total_mib > 0 && total_mib / 4 < vram_mib { total_mib / 4 } else { vram_mib };
        let eighth = if total_mib > 0 { total_mib / 8 } else { 0 };
        let reserve = if VRAM_RESERVE_MIB as int > eighth { VRAM_RESERVE_MIB as int } else { eighth };
        let avail = free_mib + (if own_mib > 0 { own_mib } else { 0 }) - reserve;
        if free_mib >= 0 && avail < quarter { avail } else { quarter }
    }

    /// Memory that goes from free to the bake's own changes nothing: the pool's growth never tells it to shrink.
    pub proof fn own_growth_keeps_the_pool(vram_mib: int, total_mib: int, free_mib: int, own_mib: int, took: int)
        requires
            0 <= took <= free_mib,
            own_mib >= 0,
        ensures
            spec_pool_mib(vram_mib, total_mib, free_mib - took, own_mib + took) == spec_pool_mib(vram_mib, total_mib, free_mib, own_mib),
    {
    }
}

/// Pool page count for a budget of `vram_mib`, capped at a quarter of `total_mib` (0 = unknown) and at what
/// `max(VRAM_RESERVE_MIB, total_mib / 8)` leaves of `free_mib` and `own_mib`, clamped to `1..=MAX_PAGES`.
///
/// `own_mib` is what the bake itself held when `free_mib` was read (its pages, scratch and cubes): the pool's memory
/// is not memory it has to do without. A negative `free_mib` is unknown; 0 is a card with nothing left. Overflow-free
/// for all `i32`/`i64`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r <= MAX_PAGES as i32,
        ({
            let pages = spec_pool_mib(vram_mib as int, total_mib as int, free_mib as int, own_mib as int);
            r as int == if pages < PAGE_MIB as int {
                1
            } else if pages / (PAGE_MIB as int) > MAX_PAGES as int {
                MAX_PAGES as int
            } else {
                pages / (PAGE_MIB as int)
            }
        }),
))]
pub fn pool_pages(vram_mib: i32, total_mib: i64, free_mib: i64, own_mib: i64) -> i32 {
    let mut mib: i64 = vram_mib as i64;
    if total_mib > 0 {
        let quarter = total_mib / 4;
        if quarter < mib {
            mib = quarter;
        }
    }
    if free_mib >= 0 {
        let eighth = if total_mib > 0 { total_mib / 8 } else { 0 };
        let reserve = if VRAM_RESERVE_MIB > eighth {
            VRAM_RESERVE_MIB
        } else {
            eighth
        };
        let own = if own_mib > 0 { own_mib } else { 0 };
        // neither is negative, so only their sum can pass the range: then there is more room than anyone asks for
        let past_reserve = free_mib - reserve;
        if past_reserve < mib && own < mib - past_reserve {
            mib = past_reserve + own;
        }
    }
    let pages = mib / PAGE_MIB;
    if pages < 1 {
        1
    } else if pages > MAX_PAGES as i64 {
        MAX_PAGES as i32
    } else {
        pages as i32
    }
}

/// Page ceiling of a pool with `held` resident pages and rects on its first `used`: the `pages` its budget allows
/// now, and never fewer than the area has taken.
///
/// Free memory falls while an area's textures arrive. A pool that shrank with it would throw away the light on screen
/// and bake it again, so pages go back at the area's end, or when the setting or the VRAM ladder asks for them.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= pages && r >= held && r >= used,
        r == pages || r == held || r == used,
))]
pub const fn pool_limit(pages: i32, held: i32, used: i32) -> i32 {
    let taken = if held > used { held } else { used };
    if pages > taken { pages } else { taken }
}

/// Target resident Vulkan page-array depth for a demand of `need` pages when `held` pages are
/// currently allocated and the pool ceiling is `cap`.
///
/// - Returns `0` when `cap == 0 || need == 0`.
/// - Clamps `need` and `held` to `cap`.
/// - Keeps `held` when `need <= held` (no thrashing shrink mid-area).
/// - Uses exact `need` when `exact` is true (warm area cache `AdoptPlan`).
/// - Otherwise (cold incremental pack) rounds up to an even step-2 tier capped at `cap`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (cap == 0 || need == 0) ==> r == 0,
        r <= cap,
        (cap > 0 && need > 0) ==> r >= (if need > cap { cap } else { need }),
        (held <= cap && need > 0) ==> r >= held,
        (cap > 0 && need > 0 && exact && held <= cap) ==> (
            r == if held >= (if need > cap { cap } else { need }) {
                held
            } else if need > cap {
                cap
            } else {
                need
            }
        ),
        (cap > 0 && need > 0 && !exact && held < (if need > cap { cap } else { need })) ==> ({
            let cn: int = if need > cap { cap as int } else { need as int };
            let step2: int = ((cn + 1) / 2) * 2;
            (r as int) == if step2 > cap as int { cap as int } else { step2 }
        }),
))]
pub fn lightmap_pool_alloc_layers(need: u32, held: u32, cap: u32, exact: bool) -> u32 {
    if cap == 0 || need == 0 {
        return 0;
    }
    let clamped_need = if need > cap { cap } else { need };
    let clamped_held = if held > cap { cap } else { held };
    if clamped_need <= clamped_held {
        return clamped_held;
    }
    if exact {
        return clamped_need;
    }
    if clamped_need % 2 == 1 && clamped_need < cap {
        clamped_need + 1
    } else {
        clamped_need
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= h <= MAX_AREA_HALVE,
    ensures
        r as int == spec_halve_divisor(h as int),
        1 <= r <= 256,
))]
fn halve_divisor(h: i32) -> i64 {
    let r = match h {
        0 => 1,
        1 => 4,
        2 => 16,
        3 => 64,
        _ => 256,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal_with_fuel(spec_halve_divisor, 6);
    }
    r
}

/// Halvings (0..=MAX_AREA_HALVE - area_halve) needed to fit the area's baseline texel demand under
/// `cap`. When `placed > 0`, both placed and new rects repack together so `(placed + demand)`
/// shrinks together. Overflow-free for all non-negative inputs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        placed >= 0,
        demand >= 0,
        0 <= area_halve <= MAX_AREA_HALVE,
    ensures
        0 <= r <= MAX_AREA_HALVE - area_halve,
        area_halve + r < MAX_AREA_HALVE ==> ({
            let total: int = if placed > 0 {
                if (placed as int) + (demand as int) > i64::MAX as int {
                    i64::MAX as int
                } else {
                    (placed as int) + (demand as int)
                }
            } else {
                demand as int
            };
            total / spec_halve_divisor(r as int) <= cap as int
        }),
))]
pub fn halves(placed: i64, demand: i64, cap: i64, area_halve: i32) -> i32 {
    let total: i64 = if placed > 0 {
        if demand > i64::MAX - placed {
            i64::MAX
        } else {
            placed + demand
        }
    } else {
        demand
    };
    let mut halve: i32 = 0;
    while area_halve + halve < MAX_AREA_HALVE {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= area_halve <= MAX_AREA_HALVE,
                0 <= halve,
                halve <= MAX_AREA_HALVE - area_halve,
                total >= 0,
                total as int == if placed > 0 {
                    if (placed as int) + (demand as int) > i64::MAX as int {
                        i64::MAX as int
                    } else {
                        (placed as int) + (demand as int)
                    }
                } else {
                    demand as int
                },
            ]);
            verus_builtin::decreases(MAX_AREA_HALVE - area_halve - halve);
        });
        if total / halve_divisor(halve) <= cap {
            return halve;
        }
        halve += 1;
    }
    halve
}

/// One surface as the lightmap holds it (`LightmapBake.Rect`): where it is, and the sides of its rect, which has the
/// density of tier `tier`. In an area that was baked at half the density the baseline of tier 2 has that of tier 3.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub struct LitSurface {
    pub x: f32,
    pub y: f32,
    pub w: i32,
    pub h: i32,
    pub tier: i32,
}

/// Cells along a side of the grid `walk_texels` adds the surfaces up on, two of them to one `near`: the game's widest
/// area, 320 m, takes sixteen at the default.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const WALK_GRID: usize = 64;

/// How many places' detail the pages hold while the player walks: that of the place behind goes once the player is well past
/// it, and the half density farther off is there too.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const WALK_PLACES: i64 = 2;

/// Texels of page the rect of `s` takes at density tier `tier`: its cell, of half a page a side at most
/// (`LightmapBake.MaxRect`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn texels_at(s: &LitSurface, tier: i32) -> i64 {
    const MOST_HALVINGS: i32 = 16;
    let side = |n: i32| {
        let n = i64::from(n.max(0));
        if tier <= s.tier {
            n << s.tier.saturating_sub(tier).min(MOST_HALVINGS)
        } else {
            let d = tier.saturating_sub(s.tier).min(MOST_HALVINGS);
            (n + (1 << d) - 1) >> d
        }
    };
    let (w, h) = (side(s.w), side(s.h));
    let (long, most) = (w.max(h), i64::from(PAGE_SIZE / 2));
    let fit = |n: i64| if long > most { (n * most + long - 1) / long } else { n };
    i64::from(cell(fit(w) as i32)) * i64::from(cell(fit(h) as i32))
}

/// Texels of page an area asks for wherever in it the player walks: the baseline of every surface, and `WALK_PLACES` times
/// the full density of what stands within `near` metres of the place where that is the most. The half density farther off is
/// not counted: it gives way to what is close.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn walk_texels(surfaces: &[LitSurface], near: f32, baseline: i32) -> i64 {
    let all: i64 = surfaces.iter().map(|s| texels_at(s, baseline)).sum();
    if baseline <= 0 || !near.is_finite() || near <= 0.0 {
        return all;
    }
    let metres = near / 2.0;
    let (x0, y0) = surfaces.iter().fold((f32::INFINITY, f32::INFINITY), |(x, y), s| (x.min(s.x), y.min(s.y)));
    // a place past the grid, or no place at all, is counted in the cell the cast ends in
    let along = |v: f32, v0: f32| (((v - v0) / metres) as usize).min(WALK_GRID - 1);
    let mut full = vec![0i64; WALK_GRID * WALK_GRID];
    for s in surfaces {
        full[along(s.y, y0) * WALK_GRID + along(s.x, x0)] += texels_at(s, 0);
    }
    let close = |x: usize, y: usize| {
        let round = |at: usize| at.saturating_sub(2)..(at + 3).min(WALK_GRID);
        let cells = round(y).flat_map(|cy| round(x).map(move |cx| (cx, cy)));
        let within = cells.filter(|&(cx, cy)| cx.abs_diff(x).pow(2) + cy.abs_diff(y).pow(2) <= 4);
        within.map(|(cx, cy)| full[cy * WALK_GRID + cx]).sum::<i64>()
    };
    let most = (0..full.len()).filter(|&i| full[i] > 0).map(|i| close(i % WALK_GRID, i / WALK_GRID)).max().unwrap_or(0);
    all.saturating_add(most.saturating_mul(WALK_PLACES))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_and_budget_oracles_match_selfcheck() {
        assert_eq!(cell(1), 8);
        assert_eq!(cell(4), 8);
        assert_eq!(cell(5), 12);
        assert_eq!(cell(100), 104);
        assert_eq!(cell(50), 56);

        assert_eq!(pool_pages(480, 8192, -1, 0), 10);
        assert_eq!(pool_pages(480, 1024, -1, 0), 5);
        assert_eq!(pool_pages(480, 0, -1, 0), 10);
        assert_eq!(pool_pages(480, 8192, 1264, 0), 5);
        assert_eq!(pool_pages(480, 0, 1260, 0), 4);
        assert_eq!(pool_pages(1536, 0, -1, 0), 32);
        assert_eq!(pool_pages(9999, 0, -1, 0), 32);
        assert_eq!(pool_pages(40, 0, -1, 0), 1);

        assert_eq!(halves(100, 12, 107, 0), 1);
        assert_eq!(halves(0, 112, 107, 0), 1);
        assert_eq!(halves(0, 50, 107, 0), 0);
        assert_eq!(halves(0, 1i64 << 40, 107, 2), 2);
    }

    #[test]
    fn the_pools_own_memory_never_shrinks_it() {
        // By hand, on an 8 GiB card with 1500 MiB free: 1500 - 1024 = 476 MiB, nine pages of 48.
        let (free, bake) = (1500, 272);
        assert_eq!(pool_pages(480, 8192, free, 0), 9);
        // The bake takes four pages and its scratch out of that free memory, and gives the scratch back.
        for own in [48, 96, 4 * 48, 4 * 48 + bake, 9 * 48 + bake] {
            assert_eq!(pool_pages(480, 8192, free - own, own), 9, "the pool holds {own} MiB");
        }
        // Textures that take the memory do lower it, and a card past its budget has room for one page, not for ten.
        assert_eq!(pool_pages(480, 8192, free - 400, 0), 1);
        assert_eq!(pool_pages(480, 8192, 0, 0), 1);
        assert_eq!(pool_pages(480, 8192, 0, 192), 1);
        // The ends of the range.
        assert_eq!(pool_pages(480, i64::MAX, i64::MAX, i64::MAX), 10);
        assert_eq!(pool_pages(i32::MIN, i64::MIN, i64::MAX, i64::MAX), 1);
        assert_eq!(pool_pages(480, i64::MIN, i64::MIN, i64::MIN), 10);
    }

    #[test]
    fn a_pool_keeps_what_the_area_has_taken() {
        assert_eq!(pool_limit(10, 0, 0), 10);
        assert_eq!(pool_limit(10, 4, 3), 10);
        assert_eq!(pool_limit(1, 4, 3), 4, "less free memory takes no resident page back");
        assert_eq!(pool_limit(1, 2, 3), 3, "nor the page a rect is packed on and waits for");
    }

    /// A surface at (`x`, 0) whose baseline rect is 100 x 50 texels.
    fn lit(x: f32) -> LitSurface {
        LitSurface { x, y: 0.0, w: 100, h: 50, tier: 2 }
    }

    // By hand, a rect of 100 x 50 at the baseline and its gutters in whole blocks: 104 x 56; four times the density,
    // 400 x 200: 404 x 204.
    const BASE: i64 = 104 * 56;
    const FULL: i64 = 404 * 204;

    #[test]
    fn a_walk_asks_for_the_baseline_of_all_and_the_detail_of_one_place_twice() {
        assert_eq!(walk_texels(&[], 40.0, 2), 0);
        assert_eq!(walk_texels(&[lit(0.0)], 40.0, 2), BASE + 2 * FULL);
        // One 40 m away is close to who stands at the other; one 60 m away is not, and its own detail is no more.
        assert_eq!(walk_texels(&[lit(0.0), lit(40.0)], 40.0, 2), 2 * BASE + 2 * 2 * FULL);
        assert_eq!(walk_texels(&[lit(0.0), lit(60.0)], 40.0, 2), 2 * BASE + 2 * FULL);
        // The place that asks for the most is what counts, wherever it is: three surfaces together, far from the rest.
        let town = [lit(-300.0), lit(0.0), lit(5.0), lit(10.0), lit(400.0)];
        assert_eq!(walk_texels(&town, 40.0, 2), 5 * BASE + 2 * 3 * FULL);
    }

    #[test]
    fn a_walk_asks_the_same_whatever_density_a_surface_has_now() {
        let fine = LitSurface { w: 400, h: 200, tier: 0, ..lit(0.0) };
        assert_eq!(walk_texels(&[fine, lit(60.0)], 40.0, 2), walk_texels(&[lit(0.0), lit(60.0)], 40.0, 2));
        // No side is longer than half a page: 1500 x 300 at the baseline is 2048 x 410 in full, not 6000 x 1200.
        let long = LitSurface { w: 1500, h: 300, ..lit(0.0) };
        assert_eq!(walk_texels(&[long], 40.0, 2), 1504 * 304 + 2 * 2052 * 416);
        // With one tier there is no detail, and with four the baseline is an eighth of it.
        assert_eq!(walk_texels(&[LitSurface { tier: 0, ..lit(0.0) }], 40.0, 0), BASE);
        assert_eq!(walk_texels(&[LitSurface { tier: 3, ..lit(0.0) }], 40.0, 3), BASE + 2 * 804 * 404);
        // Baked at an eighth of the density, an area asks for the whole of it: 25 x 12 is 200 x 96 at the baseline.
        let halved = LitSurface { w: 25, h: 12, tier: 5, ..lit(0.0) };
        assert_eq!(walk_texels(&[halved], 40.0, 2), 204 * 100 + 2 * 804 * 388);
    }

    #[test]
    fn a_walk_over_places_that_are_none_ends() {
        let (nan, inf) = (LitSurface { x: f32::NAN, ..lit(0.0) }, LitSurface { x: f32::INFINITY, ..lit(0.0) });
        assert!(walk_texels(&[nan, lit(0.0), inf, lit(-1e9), lit(1e9)], 40.0, 2) >= 5 * BASE + 2 * FULL);
        for near in [f32::NAN, 0.0, -40.0, f32::INFINITY] {
            assert_eq!(walk_texels(&[lit(0.0)], near, 2), BASE);
        }
        let broken = LitSurface { w: i32::MAX, h: i32::MIN, tier: i32::MIN, ..lit(0.0) };
        assert!(walk_texels(&[broken; 3], 40.0, i32::MAX) > 0);
    }

    #[test]
    fn pool_alloc_layers_exact_and_step2_tiers() {
        // Zero cap or zero need stays unallocated.
        assert_eq!(lightmap_pool_alloc_layers(0, 0, 10, false), 0);
        assert_eq!(lightmap_pool_alloc_layers(0, 4, 10, true), 0);
        assert_eq!(lightmap_pool_alloc_layers(3, 0, 0, false), 0);

        // Cold incremental growth rounds up to even step-2 tiers, capped at cap.
        assert_eq!(lightmap_pool_alloc_layers(1, 0, 10, false), 2);
        assert_eq!(lightmap_pool_alloc_layers(2, 0, 10, false), 2);
        assert_eq!(lightmap_pool_alloc_layers(2, 2, 10, false), 2);
        assert_eq!(lightmap_pool_alloc_layers(3, 2, 10, false), 4);
        assert_eq!(lightmap_pool_alloc_layers(5, 4, 10, false), 6);
        assert_eq!(lightmap_pool_alloc_layers(1, 4, 10, false), 4);
        assert_eq!(lightmap_pool_alloc_layers(5, 0, 5, false), 5);
        assert_eq!(lightmap_pool_alloc_layers(12, 0, 5, false), 5);

        // Warm area cache (exact=true) takes exact need (never shrinking below held).
        assert_eq!(lightmap_pool_alloc_layers(1, 0, 10, true), 1);
        assert_eq!(lightmap_pool_alloc_layers(3, 0, 10, true), 3);
        assert_eq!(lightmap_pool_alloc_layers(6, 0, 10, true), 6);
        assert_eq!(lightmap_pool_alloc_layers(3, 4, 10, true), 4);
        assert_eq!(lightmap_pool_alloc_layers(12, 0, 5, true), 5);

        // Extreme u32::MAX values never overflow.
        assert_eq!(lightmap_pool_alloc_layers(u32::MAX, 0, u32::MAX, false), u32::MAX);
        assert_eq!(lightmap_pool_alloc_layers(u32::MAX - 1, 0, u32::MAX, false), u32::MAX - 1);
    }
}
