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

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS_BASE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS_FINE: u8 = 2;

/// Output of a successful `ShelfPacker::place` call.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceOutcome {
    pub placed: u8,
    pub page: i32,
    pub x: i32,
    pub y: i32,
}

/// Verified 2D shelf-packer state over `MAX_PAGES` atlas pages with strict baseline/fine class
/// separation and 4x4 compressed-block alignment.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShelfPacker {
    pub shelf_x: [i32; MAX_PAGES],
    pub shelf_y: [i32; MAX_PAGES],
    pub shelf_h: [i32; MAX_PAGES],
    pub page_class: [u8; MAX_PAGES],
    pub pack_page: i32,
    pub fine_page: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExPlaceOutcome(PlaceOutcome);

    #[verifier::external_type_specification]
    pub struct ExShelfPacker(ShelfPacker);

    /// Ghost representation of a live rect cell placed by `ShelfPacker`.
    pub ghost struct SpecPlacedRect {
        pub page: int,
        pub cls: u8,
        pub cx: int,
        pub cy: int,
        pub cw: int,
        pub ch: int,
    }

    pub open spec fn rect_valid_in_page(r: SpecPlacedRect) -> bool {
        0 <= r.page < MAX_PAGES as int
        && (r.cls == CLASS_BASE || r.cls == CLASS_FINE)
        && 0 <= r.cx && r.cw > 0 && r.cx + r.cw <= PAGE_SIZE as int
        && 0 <= r.cy && r.ch > 0 && r.cy + r.ch <= PAGE_SIZE as int
        && r.cx % (BLOCK as int) == 0
        && r.cy % (BLOCK as int) == 0
        && r.cw % (BLOCK as int) == 0
        && r.ch % (BLOCK as int) == 0
    }

    pub open spec fn rects_disjoint(a: SpecPlacedRect, b: SpecPlacedRect) -> bool {
        a.page != b.page
        || a.cx + a.cw <= b.cx
        || b.cx + b.cw <= a.cx
        || a.cy + a.ch <= b.cy
        || b.cy + b.ch <= a.cy
    }

    pub open spec fn rect_in_consumed_region(p: &ShelfPacker, r: SpecPlacedRect) -> bool {
        rect_valid_in_page(r)
        && p.page_class@[r.page] == r.cls
        && (
            (r.cy + r.ch <= p.shelf_y@[r.page] as int)
            || (
                r.cy == p.shelf_y@[r.page] as int
                && r.ch <= p.shelf_h@[r.page] as int
                && r.cx + r.cw <= p.shelf_x@[r.page] as int
            )
        )
    }

    pub open spec fn packer_wf(p: &ShelfPacker) -> bool {
        0 <= p.pack_page <= MAX_PAGES as i32
        && 0 <= p.fine_page <= MAX_PAGES as i32
        && (forall|i: int|
            #![trigger p.page_class@[i]]
            #![trigger p.shelf_x@[i]]
            #![trigger p.shelf_y@[i]]
            #![trigger p.shelf_h@[i]]
            0 <= i < MAX_PAGES as int ==> {
                let sx = p.shelf_x@[i] as int;
                let sy = p.shelf_y@[i] as int;
                let sh = p.shelf_h@[i] as int;
                let cls = p.page_class@[i];
                (cls == CLASS_NONE || cls == CLASS_BASE || cls == CLASS_FINE)
                && 0 <= sx <= PAGE_SIZE as int
                && 0 <= sy
                && 0 <= sh
                && sy + sh <= PAGE_SIZE as int
                && sx % (BLOCK as int) == 0
                && sy % (BLOCK as int) == 0
                && sh % (BLOCK as int) == 0
                && (cls == CLASS_NONE ==> sx == 0 && sy == 0 && sh == 0)
            })
    }

    /// Inductive 2D geometric invariant over all currently live placed rects:
    /// every rect is valid, block-aligned, matches its page's class, sits in the page's consumed
    /// shelf region, and is pairwise 2D disjoint from every other live rect.
    pub open spec fn placed_rects_wf(p: &ShelfPacker, rects: Seq<SpecPlacedRect>) -> bool {
        packer_wf(p)
        && (forall|i: int| 0 <= i < rects.len() ==> rect_in_consumed_region(p, #[trigger] rects[i]))
        && (forall|i: int, j: int| 0 <= i < j < rects.len() ==> rects_disjoint(rects[i], rects[j]))
    }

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

/// How many places' detail the pages hold while the player walks: one of the place behind goes only when nothing on it is
/// close any more, so two have theirs at a time.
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

/// Construct a fresh, empty `ShelfPacker`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    ensures
        packer_wf(&p),
        placed_rects_wf(&p, Seq::empty()),
        p.pack_page == 0,
        p.fine_page == 0,
        forall|i: int| 0 <= i < MAX_PAGES as int ==> p.page_class@[i] == CLASS_NONE,
))]
pub fn new_shelf_packer() -> ShelfPacker {
    ShelfPacker {
        shelf_x: [0; MAX_PAGES],
        shelf_y: [0; MAX_PAGES],
        shelf_h: [0; MAX_PAGES],
        page_class: [CLASS_NONE; MAX_PAGES],
        pack_page: 0,
        fine_page: 0,
    }
}

impl ShelfPacker {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_shelf_packer()
    }

    /// Clear all pages and cursors back to empty.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            packer_wf(final(self)),
            placed_rects_wf(final(self), Seq::empty()),
            final(self).pack_page == 0,
            final(self).fine_page == 0,
            forall|i: int| 0 <= i < MAX_PAGES as int ==> final(self).page_class@[i] == CLASS_NONE,
    ))]
    pub fn clear(&mut self) {
        let mut i: usize = 0;
        while i < MAX_PAGES {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= MAX_PAGES,
                    forall|j: int| 0 <= j < i as int ==> (
                        self.shelf_x@[j] == 0
                        && self.shelf_y@[j] == 0
                        && self.shelf_h@[j] == 0
                        && self.page_class@[j] == CLASS_NONE
                    ),
                ]);
                verus_builtin::decreases(MAX_PAGES - i);
            });
            self.shelf_x[i] = 0;
            self.shelf_y[i] = 0;
            self.shelf_h[i] = 0;
            self.page_class[i] = CLASS_NONE;
            i += 1;
        }
        self.pack_page = 0;
        self.fine_page = 0;
    }

    /// Validate and load a snapshot (e.g. from an on-disk `AreaPlan`). Rejects malformed state so
    /// untrusted files can never violate `packer_wf`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            packer_wf(old(self)),
        ensures
            packer_wf(final(self)),
            !ok ==> *final(self) == *old(self),
            ok ==> *final(self) == *src,
    ))]
    pub fn restore_checked(&mut self, src: &ShelfPacker) -> bool {
        if src.pack_page < 0
            || src.pack_page > MAX_PAGES as i32
            || src.fine_page < 0
            || src.fine_page > MAX_PAGES as i32
        {
            return false;
        }
        let mut i: usize = 0;
        while i < MAX_PAGES {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    packer_wf(self),
                    *self == *old(self),
                    i <= MAX_PAGES,
                    0 <= src.pack_page <= MAX_PAGES as i32,
                    0 <= src.fine_page <= MAX_PAGES as i32,
                    forall|j: int|
                        #![trigger src.page_class@[j]]
                        #![trigger src.shelf_x@[j]]
                        #![trigger src.shelf_y@[j]]
                        #![trigger src.shelf_h@[j]]
                        0 <= j < i as int ==> {
                        let sx = src.shelf_x@[j] as int;
                        let sy = src.shelf_y@[j] as int;
                        let sh = src.shelf_h@[j] as int;
                        let cls = src.page_class@[j];
                        (cls == CLASS_NONE || cls == CLASS_BASE || cls == CLASS_FINE)
                        && 0 <= sx <= PAGE_SIZE as int
                        && 0 <= sy
                        && 0 <= sh
                        && sy + sh <= PAGE_SIZE as int
                        && sx % (BLOCK as int) == 0
                        && sy % (BLOCK as int) == 0
                        && sh % (BLOCK as int) == 0
                        && (cls == CLASS_NONE ==> sx == 0 && sy == 0 && sh == 0)
                    },
                ]);
                verus_builtin::decreases(MAX_PAGES - i);
            });
            let cls = src.page_class[i];
            let sx = src.shelf_x[i];
            let sy = src.shelf_y[i];
            let sh = src.shelf_h[i];
            if cls != CLASS_NONE && cls != CLASS_BASE && cls != CLASS_FINE {
                return false;
            }
            if sx < 0 || sx > PAGE_SIZE || sy < 0 || sh < 0 || sy > PAGE_SIZE - sh {
                return false;
            }
            if sx % BLOCK != 0 || sy % BLOCK != 0 || sh % BLOCK != 0 {
                return false;
            }
            if cls == CLASS_NONE && (sx != 0 || sy != 0 || sh != 0) {
                return false;
            }
            i += 1;
        }
        *self = *src;
        true
    }

    /// Re-open an evicted page `p` and pull both cursors back to `min(cursor, p)` so either class
    /// can claim it next. Preserves `placed_rects_wf` for all rects on other pages.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            packer_wf(old(self)),
            0 <= page < MAX_PAGES as i32,
        ensures
            packer_wf(final(self)),
            final(self).page_class@[page as int] == CLASS_NONE,
            final(self).shelf_x@[page as int] == 0,
            final(self).shelf_y@[page as int] == 0,
            final(self).shelf_h@[page as int] == 0,
            final(self).pack_page <= page,
            final(self).fine_page <= page,
            forall|i: int| 0 <= i < MAX_PAGES as int && i != page as int ==> (
                final(self).page_class@[i] == old(self).page_class@[i]
                && final(self).shelf_x@[i] == old(self).shelf_x@[i]
                && final(self).shelf_y@[i] == old(self).shelf_y@[i]
                && final(self).shelf_h@[i] == old(self).shelf_h@[i]
            ),
            forall|rects: Seq<SpecPlacedRect>|
                placed_rects_wf(old(self), rects) ==>
                    placed_rects_wf(final(self), rects.filter(|r: SpecPlacedRect| r.page != page as int)),
    ))]
    pub fn evict_page(&mut self, page: i32) {
        let p = page as usize;
        self.shelf_y[p] = 0;
        self.shelf_h[p] = 0;
        self.shelf_x[p] = 0;
        self.page_class[p] = CLASS_NONE;
        if page < self.fine_page {
            self.fine_page = page;
        }
        if page < self.pack_page {
            self.pack_page = page;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|rects: Seq<SpecPlacedRect>|
                placed_rects_wf(old(self), rects) implies
                    placed_rects_wf(self, rects.filter(|r: SpecPlacedRect| r.page != page as int)) by {
                let pred = |r: SpecPlacedRect| r.page != page as int;
                let kept = rects.filter(pred);
                assert forall|i: int| 0 <= i < kept.len() implies rect_in_consumed_region(self, kept[i]) by {
                    lemma_filter_elem_in_orig(rects, pred, i);
                    let orig = choose|k: int| 0 <= k < rects.len() && rects[k] == kept[i] && pred(rects[k]);
                    assert(rect_in_consumed_region(old(self), rects[orig]));
                }
                assert forall|i: int, j: int| 0 <= i < j < kept.len() implies rects_disjoint(kept[i], kept[j]) by {
                    lemma_filter_pair_distinct(rects, pred, i, j);
                }
            }
        }
    }

    /// Number of pages up to the last non-empty page (`0..=MAX_PAGES`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
        requires
            packer_wf(self),
        ensures
            0 <= n <= MAX_PAGES as i32,
            forall|i: int| n as int <= i < MAX_PAGES as int ==> self.page_class@[i] == CLASS_NONE,
            n > 0 ==> self.page_class@[n as int - 1] != CLASS_NONE,
    ))]
    pub fn pages_used(&self) -> i32 {
        let mut n: usize = MAX_PAGES;
        while n > 0 && self.page_class[n - 1] == CLASS_NONE {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    n <= MAX_PAGES,
                    forall|i: int| n as int <= i < MAX_PAGES as int ==> self.page_class@[i] == CLASS_NONE,
                ]);
                verus_builtin::decreases(n);
            });
            n -= 1;
        }
        n as i32
    }

    /// Place a rect of texel size `(w, h)` and page class `cls` (`CLASS_BASE` or `CLASS_FINE`)
    /// within `0..layers`. Proves that any placed cell is 4x4 block-aligned, strictly inside
    /// `[0, PAGE_SIZE)^2`, matches `page_class[page] == cls`, and is 2D disjoint from every
    /// previously placed live rect.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            packer_wf(old(self)),
            cls == CLASS_BASE || cls == CLASS_FINE,
            0 <= layers <= MAX_PAGES as i32,
            0 <= w <= PAGE_SIZE - 2 * GUTTER,
            0 <= h <= PAGE_SIZE - 2 * GUTTER,
        ensures
            packer_wf(final(self)),
            out.placed == 0u8 || out.placed == 1u8,
            out.placed == 1u8 ==> ({
                let cw = spec_cell(w as int);
                let ch = spec_cell(h as int);
                let nr = SpecPlacedRect {
                    page: out.page as int,
                    cls,
                    cx: (out.x as int) - (GUTTER as int),
                    cy: (out.y as int) - (GUTTER as int),
                    cw,
                    ch,
                };
                0 <= out.page < layers
                && final(self).page_class@[out.page as int] == cls
                && rect_in_consumed_region(final(self), nr)
                && (forall|rects: Seq<SpecPlacedRect>|
                    placed_rects_wf(old(self), rects) ==>
                        placed_rects_wf(final(self), rects.push(nr)))
            }),
            out.placed == 0u8 ==> (
                forall|rects: Seq<SpecPlacedRect>|
                    placed_rects_wf(old(self), rects) ==>
                        placed_rects_wf(final(self), rects)
            ),
    ))]
    pub fn place(&mut self, w: i32, h: i32, cls: u8, layers: i32) -> PlaceOutcome {
        let cw = cell(w);
        let ch = cell(h);
        let mut cursor = if cls == CLASS_FINE {
            self.fine_page
        } else {
            self.pack_page
        };
        while cursor < layers {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    packer_wf(self),
                    *self == *old(self),
                    0 <= cursor <= MAX_PAGES as i32,
                    0 <= layers <= MAX_PAGES as i32,
                    cls == CLASS_BASE || cls == CLASS_FINE,
                    BLOCK <= cw <= PAGE_SIZE,
                    BLOCK <= ch <= PAGE_SIZE,
                    cw as int == spec_cell(w as int),
                    ch as int == spec_cell(h as int),
                    cw % BLOCK == 0,
                    ch % BLOCK == 0,
                ]);
                verus_builtin::decreases(layers - cursor);
            });
            let p = cursor as usize;
            let pc = self.page_class[p];
            if pc != CLASS_NONE && pc != cls {
                cursor += 1;
                continue;
            }
            let sx = self.shelf_x[p];
            let sy = self.shelf_y[p];
            let sh = self.shelf_h[p];
            if sx <= PAGE_SIZE - cw && ch <= sh {
                self.page_class[p] = cls;
                self.shelf_x[p] = sx + cw;
                if cls == CLASS_FINE {
                    self.fine_page = cursor;
                } else {
                    self.pack_page = cursor;
                }
                let out = PlaceOutcome {
                    placed: 1,
                    page: cursor,
                    x: sx + GUTTER,
                    y: sy + GUTTER,
                };
                #[cfg(verus_keep_ghost)]
                proof! {
                    let nr = SpecPlacedRect {
                        page: cursor as int,
                        cls,
                        cx: sx as int,
                        cy: sy as int,
                        cw: cw as int,
                        ch: ch as int,
                    };
                    assert(rect_in_consumed_region(self, nr));
                    assert forall|rects: Seq<SpecPlacedRect>|
                        placed_rects_wf(old(self), rects) implies
                            placed_rects_wf(self, rects.push(nr)) by {
                        let next = rects.push(nr);
                        assert forall|i: int| 0 <= i < next.len() implies rect_in_consumed_region(self, next[i]) by {
                            if i < rects.len() {
                                assert(rect_in_consumed_region(old(self), rects[i]));
                            }
                        }
                        assert forall|i: int, j: int| 0 <= i < j < next.len() implies rects_disjoint(next[i], next[j]) by {
                            if j == rects.len() {
                                let r = rects[i];
                                assert(rect_in_consumed_region(old(self), r));
                                if r.page == nr.page {
                                    if r.cy + r.ch <= sy as int {
                                        assert(r.cy + r.ch <= nr.cy);
                                    } else {
                                        assert(r.cx + r.cw <= sx as int);
                                        assert(r.cx + r.cw <= nr.cx);
                                    }
                                }
                            }
                        }
                    }
                }
                return out;
            }
            let ny = sy + sh;
            if ny <= PAGE_SIZE - ch && cw <= PAGE_SIZE {
                self.page_class[p] = cls;
                self.shelf_y[p] = ny;
                self.shelf_h[p] = ch;
                self.shelf_x[p] = cw;
                if cls == CLASS_FINE {
                    self.fine_page = cursor;
                } else {
                    self.pack_page = cursor;
                }
                let out = PlaceOutcome {
                    placed: 1,
                    page: cursor,
                    x: GUTTER,
                    y: ny + GUTTER,
                };
                #[cfg(verus_keep_ghost)]
                proof! {
                    let nr = SpecPlacedRect {
                        page: cursor as int,
                        cls,
                        cx: 0int,
                        cy: ny as int,
                        cw: cw as int,
                        ch: ch as int,
                    };
                    assert(rect_in_consumed_region(self, nr));
                    assert forall|rects: Seq<SpecPlacedRect>|
                        placed_rects_wf(old(self), rects) implies
                            placed_rects_wf(self, rects.push(nr)) by {
                        let next = rects.push(nr);
                        assert forall|i: int| 0 <= i < next.len() implies rect_in_consumed_region(self, next[i]) by {
                            if i < rects.len() {
                                let r = rects[i];
                                assert(rect_in_consumed_region(old(self), r));
                                if r.page == nr.page {
                                    assert(r.cy + r.ch <= ny as int);
                                }
                            }
                        }
                        assert forall|i: int, j: int| 0 <= i < j < next.len() implies rects_disjoint(next[i], next[j]) by {
                            if j == rects.len() {
                                let r = rects[i];
                                assert(rect_in_consumed_region(old(self), r));
                                if r.page == nr.page {
                                    assert(r.cy + r.ch <= ny as int);
                                    assert(r.cy + r.ch <= nr.cy);
                                }
                            }
                        }
                    }
                }
                return out;
            }
            cursor += 1;
        }
        if cls == CLASS_FINE {
            self.fine_page = cursor;
        } else {
            self.pack_page = cursor;
        }
        PlaceOutcome {
            placed: 0,
            page: -1,
            x: 0,
            y: 0,
        }
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    proof fn lemma_filter_elem_in_orig(
        s: Seq<SpecPlacedRect>,
        pred: spec_fn(SpecPlacedRect) -> bool,
        i: int,
    )
        requires
            0 <= i < s.filter(pred).len(),
        ensures
            exists|k: int| 0 <= k < s.len() && s[k] == s.filter(pred)[i] && pred(s[k]),
        decreases s.len(),
    {
        if s.len() == 0 {
        } else {
            let init = s.drop_last();
            let last = s.last();
            reveal(Seq::filter);
            if pred(last) {
                let fp = init.filter(pred);
                assert(s.filter(pred) == fp.push(last));
                if i < fp.len() {
                    lemma_filter_elem_in_orig(init, pred, i);
                    let k = choose|k: int| 0 <= k < init.len() && init[k] == fp[i] && pred(init[k]);
                    assert(0 <= k < s.len() && s[k] == s.filter(pred)[i] && pred(s[k]));
                } else {
                    assert(i == fp.len());
                    let k = s.len() - 1;
                    assert(0 <= k < s.len() && s[k] == s.filter(pred)[i] && pred(s[k]));
                }
            } else {
                assert(s.filter(pred) == init.filter(pred));
                lemma_filter_elem_in_orig(init, pred, i);
                let k = choose|k: int| 0 <= k < init.len() && init[k] == init.filter(pred)[i] && pred(init[k]);
                assert(0 <= k < s.len() && s[k] == s.filter(pred)[i] && pred(s[k]));
            }
        }
    }

    /// Any two distinct positions in `s.filter(pred)` come from two distinct positions in `s`,
    /// preserving pairwise disjointness.
    proof fn lemma_filter_pair_distinct(
        s: Seq<SpecPlacedRect>,
        pred: spec_fn(SpecPlacedRect) -> bool,
        i: int,
        j: int,
    )
        requires
            0 <= i < j < s.filter(pred).len(),
            forall|a: int, b: int| 0 <= a < b < s.len() ==> rects_disjoint(s[a], s[b]),
        ensures
            rects_disjoint(s.filter(pred)[i], s.filter(pred)[j]),
        decreases s.len(),
    {
        if s.len() == 0 {
        } else {
            let init = s.drop_last();
            let last = s.last();
            reveal(Seq::filter);
            if pred(last) {
                let fp = init.filter(pred);
                assert(s.filter(pred) == fp.push(last));
                if j < fp.len() {
                    lemma_filter_pair_distinct(init, pred, i, j);
                } else {
                    assert(j == fp.len());
                    assert(s.filter(pred)[j] == last);
                    lemma_filter_elem_in_orig(init, pred, i);
                    let orig = choose|k: int| 0 <= k < init.len() && init[k] == fp[i] && pred(init[k]);
                    assert(0 <= orig < s.len() - 1);
                    assert(rects_disjoint(s[orig], s[s.len() - 1]));
                }
            } else {
                assert(s.filter(pred) == init.filter(pred));
                lemma_filter_pair_distinct(init, pred, i, j);
            }
        }
    }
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

    #[test]
    fn shelf_packer_matches_selfcheck_and_separates_classes() {
        let mut p = ShelfPacker::new();
        let a = p.place(100, 50, CLASS_BASE, 1);
        let b = p.place(100, 40, CLASS_BASE, 1);
        assert_eq!((a.placed, a.page, a.x, a.y), (1, 0, 2, 2));
        assert_eq!((b.placed, b.page, b.x, b.y), (1, 0, 106, 2));
        let c = p.place(4000, 60, CLASS_BASE, 1);
        assert_eq!((c.placed, c.page, c.x, c.y), (1, 0, 2, 58));
        let big = p.place(4000, 4000, CLASS_BASE, 1);
        assert_eq!(big.placed, 0);

        // Class separation & eviction reuse.
        p.clear();
        let rb = p.place(100, 50, CLASS_BASE, 2);
        let rf = p.place(100, 50, CLASS_FINE, 2);
        assert_eq!(rb.page, 0);
        assert_eq!(rf.page, 1);
        assert_eq!(p.pages_used(), 2);
        p.evict_page(1);
        assert_eq!(p.pages_used(), 1);
        let fill = p.place(4000, 4080, CLASS_FINE, 2);
        assert_eq!((fill.placed, fill.page), (1, 1));
    }
}
