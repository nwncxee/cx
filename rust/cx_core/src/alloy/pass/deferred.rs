//! The deferred path's pure rules on Vulkan (`cx_alloy::deferred`, ADR 0029): its workgroups, the walk's list
//! source, which surface records a frame needs, when the light record is the full one, the visibility record's
//! size, the counters' sampled frames, the light upload, each cube slot's static light and the mover debt, and
//! which walk and film stages a frame binds.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Invocations per group per axis of the walk, film, sun and mover debt stages (their `local_size`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP: i32 = 16;

/// Invocations per group per axis of the shadow record writer (`cx_defshadow_cs`'s `local_size`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SH_GROUP: i32 = 8;

/// The code in a light record's last float at and past which the light is static.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATIC_LIGHT_MIN: i32 = 128;

/// A static light's code base and the stride of one light set (C# `AlloyLights.LightStatic`,
/// `AlloyLights.LightSetStride`): a static light's cube slot is its code past the base, modulo the stride.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_STATIC: i32 = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_SET_STRIDE: i32 = 512;

/// Shadow cube slots (C# `CasterPass.MaxCubes`): the mover debt's `uSlotLight` table length.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CUBES: usize = 64;

/// The counters' words, as `cx_deferred_cs` lays them out: four overflow and miss counts, the four an older walk's
/// census adds to, then the period line's three.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATS_WORDS: usize = 12;

/// Where the period line's three sit: pixels the walk lit, the entries they walked, the most one walked.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WALK_WORD: usize = 8;

/// Frames between two sampled frames of the counters.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATS_PERIOD: u32 = 300;

/// Lights the walk's tile lists can name (`cx_deferred_cs`'s `CX_TILE_LIGHTS`): an area with more walks each
/// pixel's froxel list instead.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_LIGHTS: i32 = 4096;

/// The smallest light record buffer: an area with no lights still binds one.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHTS_MIN_BYTES: i64 = 64;

/// The walk's list sources (the block's `uTiles`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILES_FROXEL: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILES_TABLE: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILES_ALL: i32 = 2;

/// The program slots (`cx_alloy::deferred::SLOT_*`, the shim's `VkDefSlot*`): the four every deferred frame
/// needs, the dedicated sun pass, the walk with in-loop taps, the walk and film pair with wave lockstep, and the walk that lights
/// skin and strands of hair (`CX_KIND_WALK`), plain and with wave lockstep. That one is a program of its own because what it does
/// to those pixels costs all the others registers: a frame that marks nothing keeps the walk it had.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_SHADOW: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_WALK: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_FILM: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_DEBT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_SUN: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_INLOOP: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_WAVE: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_WAVE_FILM: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_KIND: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_KIND_WAVE: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOTS: usize = 10;

/// The four stages the path stands down without.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BASE: u16 = 0b1111;
/// The in-loop-tap walk's bit.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INLOOP_BIT: u16 = 0b0010_0000;
/// The wave lockstep pair's bits, built and refused together.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_PAIR: u16 = 0b1100_0000;
/// The bits of the walk that lights skin and strands, plain and with wave lockstep.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_BIT: u16 = 0b01_0000_0000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_WAVE_BIT: u16 = 0b10_0000_0000;
/// The dedicated sun pass's bit.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SUN_BIT: u16 = 0b0001_0000;

/// Workgroups of [`GROUP`] covering `n` invocations; 0 for none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        n >= 0,
    ensures
        r >= 0,
        r * 16 >= n,
        r * 16 < n + 16,
))]
pub const fn groups(n: i32) -> i32 {
    n / GROUP + if n % GROUP == 0 { 0 } else { 1 }
}

/// Shadow record workgroups of [`SH_GROUP`] covering `n` invocations; 0 for none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        n >= 0,
    ensures
        r >= 0,
        r * 8 >= n,
        r * 8 < n + 8,
))]
pub const fn sh_groups(n: i32) -> i32 {
    n / SH_GROUP + if n % SH_GROUP == 0 { 0 } else { 1 }
}

/// One side of the visibility record at `shadow.deferredres` `div` (below 1 reads as 1): `n` rounded up.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn record_side(n: i32, div: i32) -> i32 {
    let d = if div > 1 { div } else { 1 };
    n / d + if n % d == 0 { 0 } else { 1 }
}

/// The mover occlusion record's side for a frame side of `n`: half, rounded up.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= n && n < i32::MAX,
    ensures
        r >= 0,
        2 * r >= n,
        2 * r <= n + 1,
))]
pub const fn half_side(n: i32) -> i32 {
    (n + 1) / 2
}

/// The walk's list source: [`TILES_TABLE`] each tile's list gathered off the froxel table, [`TILES_ALL`] every
/// light of the area tested per tile on a frame with no table, [`TILES_FROXEL`] each pixel's own froxel list --
/// `light.deferredtiles` (`knob`) off, or an area with more lights than the tile's bitmasks span.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= 2,
        lights > 4096 ==> r == 0,
        lights <= 4096 && !table ==> r == 2,
        lights <= 4096 && table ==> r == (if knob { 1i32 } else { 0i32 }),
))]
pub const fn tiles(knob: bool, table: bool, lights: i32) -> i32 {
    if lights > TILE_LIGHTS {
        TILES_FROXEL
    } else if !table {
        TILES_ALL
    } else if knob {
        TILES_TABLE
    } else {
        TILES_FROXEL
    }
}

/// The consumers of the three surface records: the walk, its shadow pass, mover debt, the baked tile-light volume,
/// and the dedicated deferred sun pass.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (lights > 0 || debt || film || vol || sun),
))]
pub const fn needs_surface_records(lights: i32, debt: bool, film: bool, vol: bool, sun: bool) -> bool {
    lights > 0 || debt || film || vol || sun
}

/// The walk writes the full light record: a reader needs it, or an override stage (only the embedded ones understand
/// the 1x1 stand-in) runs. A true 1x1 viewport writes normally.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (reader || external_walk || external_film || (w == 1 && h == 1)),
))]
pub const fn full_light_record(reader: bool, external_walk: bool, external_film: bool, w: i32, h: i32) -> bool {
    reader || external_walk || external_film || (w == 1 && h == 1)
}

/// The shadow record writer runs: a point light walks, a shadow-casting one is uploaded, this frame's cubes are
/// baked, and neither "every light" escape (`shadow.cap 0`, `shadow.perpixel 0`) is on.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> any_point && shadow_lights > 0 && cubes_fresh && cubes > 0 && budget,
))]
pub const fn shadow_on(any_point: bool, shadow_lights: i32, cubes_fresh: bool, cubes: i32, budget: bool) -> bool {
    any_point && shadow_lights > 0 && cubes_fresh && cubes > 0 && budget
}

/// One frame in [`STATS_PERIOD`] counts from zero and is copied out for the period line, when no copy is still in
/// flight. `frames` is the frame's count, already advanced.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> in_flight == 0,
        r ==> frames % 300 == 0,
))]
pub const fn sampled(frames: u32, in_flight: u32) -> bool {
    frames % STATS_PERIOD == 0 && in_flight == 0
}

/// The light record buffer's size for `len` staged bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 64,
        r >= len,
))]
pub const fn lights_want(len: i64) -> i64 {
    if len > LIGHTS_MIN_BYTES { len } else { LIGHTS_MIN_BYTES }
}

/// The staged records go up: not when the same upload generation of the same length is already there (generation 0
/// is the rig's "no generation yet" and always goes).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !r ==> generation > 0 && generation == have_gen && len == have_len,
))]
pub const fn upload_due(generation: i32, len: i64, have_gen: i32, have_len: i64) -> bool {
    !(have_gen == generation && have_len == len && generation > 0)
}

/// The cube slot of a light whose code is `code` (truncated), when it is static; negative for none.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn static_slot(code: i32) -> i32 {
    if code < STATIC_LIGHT_MIN { -1 } else { (code - LIGHT_STATIC) % LIGHT_SET_STRIDE }
}

/// The walk and film stages a frame binds: the wave lockstep pair while `light.deferredwave` asks on a device with
/// ballot and the pair is built, else the shipped pair; an "every light" escape swaps the walk for its in-loop-tap
/// variant when that is built, which lights skin and strands as well; and a frame that draws some (`kinds`) has the walk that does,
/// with lockstep as the other (`kind_ready` is the one of [`frame_wants`]).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 == SLOT_WALK || r.0 == SLOT_INLOOP || r.0 == SLOT_WAVE || r.0 == SLOT_KIND || r.0 == SLOT_KIND_WAVE,
        r.1 == SLOT_FILM || r.1 == SLOT_WAVE_FILM,
        r.0 == SLOT_INLOOP ==> escape && inloop_ready,
        (r.0 == SLOT_KIND || r.0 == SLOT_KIND_WAVE) ==> kinds && kind_ready,
        r.0 == SLOT_KIND_WAVE ==> wave_ops && wave_knob,
        r.1 == SLOT_WAVE_FILM ==> wave_ops && wave_knob && wave_ready,
))]
pub const fn pick(
    wave_ops: bool,
    wave_knob: bool,
    wave_ready: bool,
    escape: bool,
    inloop_ready: bool,
    kinds: bool,
    kind_ready: bool,
) -> (u8, u8) {
    let wave = wave_ops && wave_knob && wave_ready;
    let film = if wave { SLOT_WAVE_FILM } else { SLOT_FILM };
    let walk = if escape && inloop_ready {
        SLOT_INLOOP
    } else if kinds && kind_ready {
        if wave_ops && wave_knob { SLOT_KIND_WAVE } else { SLOT_KIND }
    } else if wave {
        SLOT_WAVE
    } else {
        SLOT_WALK
    };
    (walk, film)
}

/// The optional stages a frame asks for on top of [`BASE`]: the in-loop variant under an escape, the wave pair
/// while `light.deferredwave` asks on a device with ballot, and on a frame that draws skin or strands the walk that lights them.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !escape && !(wave_ops && wave_knob) && !kinds ==> r == BASE,
))]
pub const fn frame_wants(escape: bool, wave_ops: bool, wave_knob: bool, kinds: bool) -> u16 {
    let mut w = BASE;
    if escape {
        w |= INLOOP_BIT;
    }
    if wave_ops && wave_knob {
        w |= WAVE_PAIR;
    }
    if kinds && !escape {
        w |= if wave_ops && wave_knob { KIND_WAVE_BIT } else { KIND_BIT };
    }
    w
}

/// The one cx.log line a device without wave operations gets, the first time; true marks it said.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (!wave_ops && !noted),
))]
pub const fn wave_note_due(wave_ops: bool, noted: bool) -> bool {
    !wave_ops && !noted
}

/// The line [`wave_note_due`] says.
pub const WAVE_NOTE: &str = "AlloyRenderer: this device's subgroups offer no ballot -- the deferred walk runs without wave \
                             lockstep, each pixel reading its own copy of every light record";

/// A light record's code (its last float) as a whole number, as the shim's `(int)` reads it: truncated, saturating,
/// NaN 0.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn code_of(f: f32) -> i32 {
    f as i32
}

/// Which light record holds each cube slot's static light, off the staged records (eight floats each: position and
/// reach, then colour and code); -1 for none. A later record of the same slot wins.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn slot_lights(records: &[f32], table: &mut [f32; MAX_CUBES]) {
    table.fill(-1.0);
    for (i, r) in records.chunks_exact(8).enumerate() {
        let slot = static_slot(code_of(r[7]));
        if slot >= 0 && (slot as usize) < MAX_CUBES {
            table[slot as usize] = i as f32;
        }
    }
}

/// A mover under one of the cube slots' static lights owes a baked surface a shadow -- what the debt dispatch is
/// for: the lightmap's mover mode is the debt's (1), this frame's cubes are baked, and a slot below `cubes` with a
/// static light has a dynamic page.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn debt_owed(table: &[f32; MAX_CUBES], cubes: i32, dyn_page: &[f32], mover_mode: i32, cubes_fresh: bool) -> bool {
    if mover_mode != 1 || !cubes_fresh {
        return false;
    }
    let n = if cubes > 0 { cubes as usize } else { 0 };
    (0..n.min(MAX_CUBES).min(dyn_page.len())).any(|i| table[i] >= 0.0 && dyn_page[i] > 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(code: f32) -> [f32; 8] {
        [0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, code]
    }

    #[test]
    fn groups_cover() {
        assert_eq!(groups(0), 0);
        assert_eq!(groups(1), 1);
        assert_eq!(groups(16), 1);
        assert_eq!(groups(17), 2);
        assert_eq!(groups(1728), 108);
        assert_eq!(sh_groups(985), 124);
    }

    #[test]
    fn sides() {
        assert_eq!(record_side(1728, 2), 864);
        assert_eq!(record_side(985, 2), 493);
        assert_eq!(record_side(985, 0), 985);
        assert_eq!(record_side(985, -3), 985);
        assert_eq!(half_side(985), 493);
        assert_eq!(half_side(1), 1);
    }

    #[test]
    fn list_source() {
        assert_eq!(tiles(true, true, 10), TILES_TABLE);
        assert_eq!(tiles(false, true, 10), TILES_FROXEL);
        assert_eq!(tiles(true, false, 10), TILES_ALL);
        assert_eq!(tiles(true, true, TILE_LIGHTS), TILES_TABLE);
        assert_eq!(tiles(true, true, TILE_LIGHTS + 1), TILES_FROXEL);
        assert_eq!(tiles(true, false, TILE_LIGHTS + 1), TILES_FROXEL);
    }

    #[test]
    fn records_and_full_record() {
        assert!(!needs_surface_records(0, false, false, false, false));
        assert!(needs_surface_records(1, false, false, false, false));
        assert!(needs_surface_records(0, true, false, false, false));
        assert!(needs_surface_records(0, false, true, false, false));
        assert!(needs_surface_records(0, false, false, true, false));
        assert!(needs_surface_records(0, false, false, false, true));
        assert!(!full_light_record(false, false, false, 1728, 985));
        assert!(full_light_record(true, false, false, 1728, 985));
        assert!(full_light_record(false, true, false, 1728, 985));
        assert!(full_light_record(false, false, true, 1728, 985));
        assert!(full_light_record(false, false, false, 1, 1));
        assert!(!full_light_record(false, false, false, 1, 2));
    }

    #[test]
    fn samples_one_frame_a_period() {
        assert!(!sampled(299, 0));
        assert!(sampled(300, 0));
        assert!(!sampled(300, 300));
        assert!(sampled(600, 0));
    }

    #[test]
    fn upload_skips_the_same_generation() {
        assert!(upload_due(1, 64, -1, -1));
        assert!(!upload_due(1, 64, 1, 64));
        assert!(upload_due(1, 96, 1, 64));
        assert!(upload_due(0, 64, 0, 64));
        assert_eq!(lights_want(0), 64);
        assert_eq!(lights_want(4096), 4096);
    }

    #[test]
    fn picks() {
        let plain = |ops, knob, ready, escape, inloop| pick(ops, knob, ready, escape, inloop, false, true);
        assert_eq!(plain(true, true, true, false, false), (SLOT_WAVE, SLOT_WAVE_FILM));
        assert_eq!(plain(false, true, true, false, false), (SLOT_WALK, SLOT_FILM));
        assert_eq!(plain(true, true, false, false, false), (SLOT_WALK, SLOT_FILM));
        assert_eq!(plain(true, true, true, true, true), (SLOT_INLOOP, SLOT_WAVE_FILM));
        assert_eq!(plain(true, true, true, true, false), (SLOT_WAVE, SLOT_WAVE_FILM));
        assert_eq!(frame_wants(false, false, true, false), BASE);
        assert_eq!(frame_wants(true, false, false, false), BASE | INLOOP_BIT);
        assert_eq!(1 << SLOT_INLOOP, INLOOP_BIT);
        assert_eq!(1 << SLOT_SUN, SUN_BIT);
        assert_eq!((1 << SLOT_WAVE) | (1 << SLOT_WAVE_FILM), WAVE_PAIR);
        assert_eq!(frame_wants(false, true, true, false), BASE | WAVE_PAIR);
    }

    /// The walk a frame with skin or strands picks is the one it asked for, and until that is built the one without.
    #[test]
    fn a_marked_frame_has_a_walk_of_its_own() {
        assert_eq!([1 << SLOT_KIND, 1 << SLOT_KIND_WAVE], [KIND_BIT, KIND_WAVE_BIT]);
        for (ops, knob) in [(false, false), (false, true), (true, false), (true, true)] {
            let (walk, film) = pick(ops, knob, true, false, false, true, true);
            let stock = pick(ops, knob, true, false, false, true, false);
            assert_eq!(frame_wants(false, ops, knob, true) & !WAVE_PAIR, BASE | 1 << walk, "{ops} {knob}");
            assert_eq!((stock, film), (pick(ops, knob, true, false, false, false, true), stock.1), "{ops} {knob}");
        }
        assert_eq!(frame_wants(true, true, true, true), BASE | INLOOP_BIT | WAVE_PAIR, "every light in the loop lights them too");
        assert_eq!(pick(true, true, true, true, true, true, true).0, SLOT_INLOOP);
    }

    #[test]
    fn slot_table_and_debt() {
        let mut v = alloc::vec::Vec::new();
        for c in [0.0, 256.0 + 3.0, 127.9, 256.0 + 512.0 + 5.0, 200.0, f32::NAN, 1e12, 256.0 + 3.0] {
            v.extend_from_slice(&rec(c));
        }
        let mut t = [0.0; MAX_CUBES];
        slot_lights(&v, &mut t);
        assert_eq!(t[3], 7.0, "a later record of the same slot wins");
        assert_eq!(t[5], 3.0);
        assert_eq!(t.iter().filter(|x| **x >= 0.0).count(), 2, "codes below the base and past the slots name none");
        let mut dynp = [0.0; MAX_CUBES];
        assert!(!debt_owed(&t, 8, &dynp, 1, true));
        dynp[5] = 1.0;
        assert!(debt_owed(&t, 8, &dynp, 1, true));
        assert!(!debt_owed(&t, 5, &dynp, 1, true), "a slot past this frame's cubes owes nothing");
        assert!(!debt_owed(&t, 8, &dynp, 0, true));
        assert!(!debt_owed(&t, 8, &dynp, 1, false));
        assert!(!debt_owed(&t, -1, &dynp, 1, true));
    }

    #[test]
    fn wave_note_once() {
        assert!(wave_note_due(false, false));
        assert!(!wave_note_due(false, true));
        assert!(!wave_note_due(true, false));
    }
}
