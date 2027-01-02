//! The near snow surface's C ABI (`cx_alloy::snow_sheet`, `cx_core::alloy::pass::snow_sheet`), for the shim's
//! `AlloyRenderer.VkSnowSheet`: whether and where a frame draws it, its stage begun, and its dispatch recorded.
//!
//! **Thread:** every export is the game thread's. Four calls a frame while the surface draws, none while it is off.

use cx_alloy::snow_sheet::{SNOW_SHEET, SheetOut};
use cx_core::alloy::pass::snow_sheet::{
    GROUND_DEEP_M, GROUND_SIDE_M, GROUND_TEXELS, IMAGE_H, IMAGE_W, SheetAsk, SheetBox, SheetGround, SheetPlan, VERTICES, draws, ground_next,
    plan, round_eye,
};
use cx_vk::Device;
use cx_vk::types::ImageId;

use super::pass::{dev_in, out_ok};
use super::pass_fog::{FogBindSet, set_in};

const FAILED: u8 = cx_alloy::status::FAILED;

/// The `n` boxes at `p`; `None` for a bad pointer.
///
/// # Safety
/// `p` valid for `n` reads (null at 0).
unsafe fn boxes<'a>(p: *const SheetBox, n: u32) -> Option<&'a [SheetBox]> {
    if n == 0 {
        return Some(&[]);
    }
    (!p.is_null() && p.is_aligned()).then(|| unsafe { core::slice::from_raw_parts(p, n as usize) })
}

/// Would a frame asked for as `*ask` draw the surface? Asked before anything is gathered for it. 2 when it would also cover
/// all that is near the eye, 1 when not all of it; 0 for none, or a bad argument.
///
/// # Safety
/// `ask` readable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_snow_sheet_draws(ask: *const SheetAsk) -> u8 {
    if ask.is_null() || !ask.is_aligned() {
        return 0;
    }
    let a = unsafe { ask.read() };
    u8::from(draws(&a)) * (1 + u8::from(round_eye(&a)))
}

/// Where the surface of that frame lies, into `*out`: clear of what it would bury of the `n_things` things near it, and of
/// the `n_waters` parts of water. 0 when the frame draws none, or for a bad argument.
///
/// # Safety
/// `ask` readable and aligned; the lists valid for their counts and aligned (null at 0); `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_snow_sheet_plan(
    ask: *const SheetAsk,
    things: *const SheetBox,
    n_things: u32,
    waters: *const SheetBox,
    n_waters: u32,
    out: *mut SheetPlan,
) -> u8 {
    if unsafe { cxrs_alloy_snow_sheet_draws(ask) } == 0 || !out_ok(out) {
        return 0;
    }
    let (Some(things), Some(waters)) = (unsafe { boxes(things, n_things) }, unsafe { boxes(waters, n_waters) }) else {
        return 0;
    };
    let p = plan(&unsafe { ask.read() }, things, waters);
    unsafe { out.write(p) };
    1
}

/// Whether the stage stands on `dev` (`SheetState::begin`): `READY`, `NEED_PROGRAMS`, or `FAILED` once it was refused.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_snow_sheet_begin(dev: *const Device) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    SNOW_SHEET.lock().begin(d)
}

/// Where the map of the ground's height goes for the surface of the frame asked for as `*ask`, the `frame`th, into `*map`: 1 when it is
/// to be drawn there, 0 (nothing written) while the one `*map` tells of does, or for a bad argument. `stirred`: the scenery has
/// changed since that one was drawn.
///
/// # Safety
/// `ask` readable and aligned; `map` readable, writable and aligned, and not part of `ask`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_snow_sheet_ground(ask: *const SheetAsk, frame: i32, stirred: u8, map: *mut SheetGround) -> u8 {
    if ask.is_null() || !ask.is_aligned() || !out_ok(map) {
        return 0;
    }
    let Some(next) = ground_next(unsafe { &*map }, unsafe { ask.read() }.focus, frame, stirred != 0) else { return 0 };
    unsafe { map.write(next) };
    1
}

/// The shim was refused the surface's image or one of its draws: it stands down, which is said once.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_snow_sheet_stand_down(dev: *const Device) {
    if let Some(d) = unsafe { dev_in(dev) } {
        SNOW_SHEET.lock().stand_down(d);
    }
}

/// Records the dispatch over `*set`, which writes `image`, into the shared encoder; `RECORDED` with the bytes for
/// `cxrs_alloy_take`. `FAILED` for a bad argument.
///
/// # Safety
/// `set` readable and aligned, its lists as [`set_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_snow_sheet_record(set: *const FogBindSet, image: u32, out: *mut SheetOut) -> u8 {
    if !out_ok(out) || set.is_null() || !set.is_aligned() {
        return FAILED;
    }
    let s = unsafe { set.read() };
    let Some(b) = (unsafe { set_in(&s) }) else { return FAILED };
    let mut o = SheetOut::default();
    SNOW_SHEET.lock().record(&b, ImageId(image), &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `SheetAsk`, 1 `SheetPlan`, 2 `SheetBox`, 3
/// `SheetOut`, 7 `SheetGround`; then the numbers it holds of its own: 4 and 5 the sides of the image, 6 the vertices of a draw, 8 the
/// texels a side of the map of the ground, 9 and 10 the centimetres of its side and its depth. 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_snow_sheet_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<SheetAsk>(),
        1 => size_of::<SheetPlan>(),
        2 => size_of::<SheetBox>(),
        3 => size_of::<SheetOut>(),
        4 => IMAGE_W as usize,
        5 => IMAGE_H as usize,
        6 => VERTICES as usize,
        7 => size_of::<SheetGround>(),
        8 => GROUND_TEXELS as usize,
        9 => (GROUND_SIDE_M * 100.0 + 0.5) as usize,
        10 => (GROUND_DEEP_M * 100.0 + 0.5) as usize,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASK: SheetAsk = SheetAsk {
        focus: [10.0, 10.0, 0.0],
        cover: 1.0,
        full_m: 0.1,
        extent: [40.0, 40.0],
        on: 1,
        view: 1,
        maps: 1,
        _pad: 0,
        eye: [10.0, 6.0],
    };

    #[test]
    fn a_plan_is_made_of_the_lists_and_none_while_off() {
        let bag = SheetBox { min: [10.5, 9.5, 0.0], max: [11.5, 10.5, 0.25], kind: 0 };
        let water = SheetBox { min: [0.0, 0.0, -1.0], max: [10.0, 10.0, -1.0], kind: 0 };
        let ask = |a: &SheetAsk, n_things, n_waters| {
            let mut p = SheetPlan::default();
            let got = unsafe { cxrs_alloy_snow_sheet_plan(a, &bag, n_things, &water, n_waters, &mut p) };
            (got, p)
        };
        let (got, p) = ask(&ASK, 1, 1);
        assert_eq!((got, p.count, p.items[0], p.item_z[0], p.water_z[0]), (1, [1, 1], [11.0, 10.0, 0.5, 0.5], 0.0, -1.0));
        assert_eq!(ask(&ASK, 0, 0).1.count, [0, 0]);
        assert_eq!(ask(&SheetAsk { on: 0, ..ASK }, 1, 1), (0, SheetPlan::default()));
        let says = |a: &SheetAsk| unsafe { cxrs_alloy_snow_sheet_draws(a) };
        assert_eq!([ASK, SheetAsk { eye: [10.0, -10.0], ..ASK }, SheetAsk { on: 0, ..ASK }].map(|a| says(&a)), [2, 1, 0]);
    }

    #[test]
    fn the_map_of_the_ground_is_asked_for_once() {
        let mut map = SheetGround::default();
        let mut ask = |frame, stirred| unsafe { cxrs_alloy_snow_sheet_ground(&ASK, frame, stirred, &mut map) };
        assert_eq!([ask(5, 0), ask(6, 0), ask(20, 1), ask(21, 0)], [1, 0, 1, 0]);
        assert_eq!((map.frame, map.draws), (20, 2));
        assert_eq!(unsafe { cxrs_alloy_snow_sheet_ground(core::ptr::null(), 9, 1, &mut map) }, 0);
        assert_eq!(unsafe { cxrs_alloy_snow_sheet_ground(&ASK, 9, 1, core::ptr::null_mut()) }, 0);
    }

    #[test]
    fn bad_pointers_are_refused() {
        let (mut p, mut o) = (SheetPlan::default(), SheetOut::default());
        assert_eq!(unsafe { cxrs_alloy_snow_sheet_draws(core::ptr::null()) }, 0);
        assert_eq!(unsafe { cxrs_alloy_snow_sheet_plan(&ASK, core::ptr::null(), 1, core::ptr::null(), 0, &mut p) }, 0);
        assert_eq!(unsafe { cxrs_alloy_snow_sheet_plan(&ASK, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_alloy_snow_sheet_begin(core::ptr::null()) }, FAILED);
        unsafe { cxrs_alloy_snow_sheet_stand_down(core::ptr::null()) };
        assert_eq!(unsafe { cxrs_alloy_snow_sheet_record(core::ptr::null(), 1, &mut o) }, FAILED);
        let of = |which| cxrs_alloy_snow_sheet_abi_size(which);
        assert_eq!([0, 1, 2, 3, 4, 5, 6].map(of), [40, 1432, 28, 8, 254, 128, 265_776]);
        assert_eq!([7, 8, 9, 10, 11].map(of), [20, 1024, 3840, 2400, 0]);
    }
}
