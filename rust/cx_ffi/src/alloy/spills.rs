//! C ABI over the free fluids' desk (`cx_host::services::alloy::spills`, `managed/Framework/RustHost.Spills.cs`). Every
//! call is the frame's.

use cx_core::alloy::sims::spill::field::{CELLS, KINDS, SheetAsk, Shown};
use cx_core::alloy::sims::spill::prints::Step;
use cx_core::alloy::sims::spill::sources::Stand;
use cx_core::alloy::sims::spill::table::{FluidRow, TABLE_BYTES_MAX};
use cx_core::alloy::sims::spill::view::{PagePush, View};
use cx_core::alloy::sims::spill::wounds::Struck;
use cx_host::services::alloy::spills::{self, DropShown, PageHead};

use super::fluid_water::{slice_from_raw, slice_from_raw_mut};

/// Reads `cx_fluids.2da`; no bytes for no table. How many models it names.
///
/// # Safety
/// `bytes` holds `len` bytes, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_table(bytes: *const u8, len: u32) -> i32 {
    // SAFETY: the caller's contract.
    let b = unsafe { slice_from_raw(bytes, (len as usize).min(TABLE_BYTES_MAX)) }.unwrap_or(&[]);
    spills::set_table(b) as i32
}

/// An object came up with `model`. 0 for a model that is no fluid.
///
/// # Safety
/// `model` holds `len` bytes, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_mint(object: u32, model: *const u8, len: u32) -> u8 {
    // SAFETY: the caller's contract.
    unsafe { slice_from_raw(model, len as usize) }.is_some_and(|m| spills::mint(object, m)).into()
}

/// An effect came up with `model`: 1 for the blood of a hit, which bleeds when `bleeds` is not 0.
///
/// # Safety
/// `model` holds `len` bytes, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_hit(object: u32, model: *const u8, len: u32, bleeds: u8) -> u8 {
    // SAFETY: the caller's contract.
    unsafe { slice_from_raw(model, len as usize) }.is_some_and(|m| spills::hit(object, m, bleeds != 0)).into()
}

/// The `i`th effect of a hit that has thrown nothing yet, 0 past the last.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spill_fresh(i: u32) -> u32 {
    spills::fresh(i as usize).unwrap_or(0)
}

/// That effect stands in the world.
///
/// # Safety
/// `struck` is null or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_strike(object: u32, struck: *const Struck) {
    // SAFETY: the caller's contract.
    if let Some(s) = unsafe { struck.as_ref() } {
        spills::strike(object, s);
    }
}

/// Whose the `i`th wound is, 0 past the last, and on which part.
///
/// # Safety
/// `part` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_wound(i: u32, part: *mut i32) -> u32 {
    let Some((body, p)) = spills::wound(i as usize).filter(|_| !part.is_null() && part.is_aligned()) else { return 0 };
    // SAFETY: checked above, room is the caller's contract.
    unsafe { part.write(p) };
    body
}

/// The `i`th wound's part is at `from`; null while it is not to be seen.
///
/// # Safety
/// `from` is null or holds three numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_bleed(i: u32, from: *const [f32; 3], dt: f32) {
    // SAFETY: the caller's contract.
    spills::bleed(i as usize, unsafe { from.as_ref() }.copied(), dt);
}

/// The wounds of a creature that is gone close; of all of them for 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spill_staunch(body: u32) {
    spills::staunch(body);
}

/// A foot comes down.
///
/// # Safety
/// `step` is null or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_step(step: *const Step) {
    // SAFETY: the caller's contract.
    if let Some(s) = unsafe { step.as_ref() } {
        spills::step(*s);
    }
}

/// A script set `name` on the object to `value`. 0 for a name that is no fluid's.
///
/// # Safety
/// `name` and `value` hold the bytes counted, or are null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_set(object: u32, name: *const u8, name_len: u32, value: *const u8, value_len: u32) -> u8 {
    // SAFETY: the caller's contract.
    let (name, value) = unsafe { (slice_from_raw(name, name_len as usize), slice_from_raw(value, value_len as usize)) };
    name.zip(value).is_some_and(|(n, v)| spills::set(object, n, v)).into()
}

/// The object is gone; what it poured stays.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spill_died(object: u32) {
    spills::died(object);
}

/// The `i`th object that is a fluid, 0 past the last.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spill_source(i: u32) -> u32 {
    spills::source(i as usize).unwrap_or(0)
}

/// The object stands in the world this frame: its place, the way it faces, how far from the player and, not 0, that its
/// place is on the screen. 0 for one that is
/// drawn as it is.
///
/// # Safety
/// `at` is null or holds seven numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_stand(object: u32, at: *const [f32; 7], dt: f32) -> u8 {
    // SAFETY: the caller's contract.
    let Some(&[x, y, z, fx, fy, distance, view]) = (unsafe { at.as_ref() }) else { return 0 };
    spills::stand(object, &Stand { at: [x, y, z], faces: [fx, fy], distance, in_view: view != 0.0 }, dt).into()
}

/// Row `i` of the table. 0 past its end.
///
/// # Safety
/// `out` is null or has room for a row.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_row(i: u32, out: *mut FluidRow) -> u8 {
    let Some(r) = spills::row(i as usize).filter(|_| !out.is_null() && out.is_aligned()) else { return 0 };
    // SAFETY: checked above, room is the caller's contract.
    unsafe { out.write(r) };
    1
}

/// Everything lying and flying goes; `area` is 1 when the player came to another one.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spill_clear(area: u8) {
    spills::clear(area != 0);
}

/// The renderer lost its pages.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spill_again() {
    spills::again();
}

/// The dispatches of the pages on the screen into `out`: how many. `depth` is the projection's M33 and M43, `snow` how high snow
/// stands over the ground at most (m), with what was spilled on top of it.
///
/// # Safety
/// `vp`, `eye`, `depth` and `size` are null or readable, `heads` holds `n` and `out` has room for as many.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_spill_view(
    vp: *const [f32; 16],
    eye: *const [f32; 3],
    depth: *const [f32; 2],
    size: *const [f32; 2],
    heads: *const PageHead,
    out: *mut PagePush,
    n: u32,
    snow: f32,
) -> u32 {
    // SAFETY: the caller's contract.
    let (Some(vp), Some(&eye), Some(&depth), Some(&size)) = (unsafe { (vp.as_ref(), eye.as_ref(), depth.as_ref(), size.as_ref()) }) else { return 0 };
    // SAFETY: the caller's contract.
    let (Some(heads), Some(out)) = (unsafe { (slice_from_raw(heads, n as usize), slice_from_raw_mut(out, n as usize)) }) else { return 0 };
    let Some(view) = View::new(vp, eye, depth, size).map(|v| v.snowed(snow)) else { return 0 };
    let pushes = heads.iter().filter(|h| h.lies != 0).filter_map(|h| view.page(h.slot, [h.x, h.y], [h.low, h.high], &h.frame));
    out.iter_mut().zip(pushes).map(|(o, p)| *o = p).count() as u32
}

/// `dt` seconds passed. 1 while anything moves.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spill_frame(dt: f32) -> u8 {
    u8::from(spills::frame(dt))
}

/// The next piece of floor to capture. 0 when none is asked for.
///
/// # Safety
/// `out` points at room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_ask(out: *mut SheetAsk) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let Some(a) = spills::take_ask() else { return 0 };
    // SAFETY: checked above, room is the caller's contract.
    unsafe { out.write(a) };
    1
}

/// The mesh of a part that stands where `ask` is captured, before its [`cxrs_spill_floor`].
///
/// # Safety
/// `ask` and the 16 numbers of `world` are null or readable, `verts` holds `floats` and `index` holds `n` numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_wall(ask: *const SheetAsk, verts: *const f32, floats: u32, stride: u32, index: *const u16, n: u32, world: *const [f32; 16]) {
    // SAFETY: the caller's contract.
    let (ask, world, v, i) = unsafe { (ask.as_ref(), world.as_ref(), slice_from_raw(verts, floats as usize), slice_from_raw(index, n as usize)) };
    if let (Some(ask), Some(world), Some(v), Some(i)) = (ask, world, v, i) {
        spills::wall(ask, v, stride as usize, i, world);
    }
}

/// Floor `id` was captured: `n` depths, none for a capture that failed.
///
/// # Safety
/// `depth` holds `n` numbers and `kinds` a sheet's [`KINDS`] times as many ground kinds, or they are null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_floor(id: u32, depth: *const f32, n: u32, kinds: *const u8) {
    // SAFETY: the caller's contract.
    let (depth, kinds) = unsafe { (slice_from_raw(depth, n as usize), slice_from_raw(kinds, KINDS * KINDS)) };
    spills::floor(id, depth.unwrap_or(&[]), kinds.unwrap_or(&[]));
}

/// The creature whose swing drew blood next, once, and whether with the off hand: null when there is none, 1 for one that is gone.
///
/// # Safety
/// `off` is null or writable. The game's own thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_drew(off: *mut u8) -> isize {
    let Some(s) = spills::drew().filter(|_| !off.is_null()) else { return 0 };
    // SAFETY: the caller's contract.
    unsafe { off.write(s.off.into()) };
    cx_host::services::anim::bridge::creature_of(s.who).unwrap_or(1)
}

/// `weapon` struck the blow [`cxrs_spill_drew`] told of last.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spill_smear(weapon: u32) {
    spills::smear(weapon);
}

/// The `i`th weapon that carries blood, 0 past the last, and its word for the renderer.
///
/// # Safety
/// `word` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_blade(i: u32, word: *mut u32) -> u32 {
    let Some((object, w)) = spills::blade(i as usize).filter(|_| !word.is_null() && word.is_aligned()) else { return 0 };
    // SAFETY: checked above, room is the caller's contract.
    unsafe { word.write(w) };
    object
}

/// The `i`th weapon was under water for `dt` seconds.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spill_wash(i: u32, dt: f32) {
    spills::wash(i as usize, dt);
}

/// The next page that changed, its cells into `cells` unless it is gone. 0 when there is none.
///
/// # Safety
/// `head` points at room for one, `cells` at room for `n`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_page(head: *mut PageHead, cells: *mut Shown, n: u32) -> u8 {
    if head.is_null() || !head.is_aligned() || (n as usize) < CELLS {
        return 0;
    }
    // SAFETY: the caller's contract.
    let Some(to) = (unsafe { slice_from_raw_mut(cells, n as usize) }) else { return 0 };
    let any = spills::take_page(|h, from| {
        to[..from.len()].copy_from_slice(from);
        // SAFETY: checked above, room is the caller's contract.
        unsafe { head.write(*h) };
    });
    u8::from(any)
}

/// The parcels in the air: how many of them `into` took.
///
/// # Safety
/// `into` has room for `n`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spill_drops(into: *mut DropShown, n: u32) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { slice_from_raw_mut(into, n as usize) }.map_or(0, spills::drops) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::{null, null_mut};

    #[test]
    fn the_exports_take_null_and_a_table_answers_by_model() {
        let table = b"2DA V2.0\n\n   Model Liters\n0  fx_wine 0.75\n";
        // SAFETY: each pointer is null or holds what its count says.
        unsafe {
            assert_eq!(cxrs_spill_table(table.as_ptr(), table.len() as u32), 1);
            assert_eq!((cxrs_spill_mint(9, b"FX_Wine".as_ptr(), 7), cxrs_spill_mint(9, null(), 7)), (1, 0));
            assert_eq!((cxrs_spill_source(0), cxrs_spill_source(1)), (9, 0));
            let set = |name: &[u8]| cxrs_spill_set(9, name.as_ptr(), name.len() as u32, b"2".as_ptr(), 1);
            assert_eq!((set(b"cxfluidliters"), set(b"other"), cxrs_spill_set(9, null(), 1, null(), 1)), (1, 0, 0));
            assert_eq!((cxrs_spill_stand(9, null(), 0.1), cxrs_spill_stand(8, &[0.0; 7], 0.1), cxrs_spill_stand(9, &[0.0; 7], 0.1)), (0, 0, 1));
            let mut row = FluidRow::default();
            assert_eq!((cxrs_spill_row(0, &raw mut row), cxrs_spill_row(4, &raw mut row), cxrs_spill_row(0, null_mut())), (1, 0, 0));
            // the bloods of a hit follow the table's own rows
            assert_eq!(cxrs_spill_row(3, &raw mut row), 1);
            assert_eq!(cxrs_spill_row(0, &raw mut row), 1);
            assert_eq!((cxrs_spill_hit(5, b"vwp_s_blood_red".as_ptr(), 15, 0), cxrs_spill_hit(5, null(), 3, 1), cxrs_spill_fresh(0)), (1, 0, 0));
            assert_eq!(cxrs_spill_wound(0, null_mut()), 0);
            cxrs_spill_strike(5, null());
            cxrs_spill_bleed(0, null(), 0.1);
            cxrs_spill_step(null());
            cxrs_spill_staunch(0);
            assert_eq!(row.liters, 0.75);
            assert_eq!(cxrs_spill_view(null(), null(), null(), null(), null(), null_mut(), 1, 0.0), 0);
            cxrs_spill_died(9);
            assert_eq!(cxrs_spill_source(0), 0);
            assert_eq!((cxrs_spill_ask(null_mut()), cxrs_spill_page(null_mut(), null_mut(), 0), cxrs_spill_drops(null_mut(), 4)), (0, 0, 0));
            assert_eq!(cxrs_spill_table(null(), 0), 0);
        }
    }
}
