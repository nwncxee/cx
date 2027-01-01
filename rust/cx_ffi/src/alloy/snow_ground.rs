//! C ABI over the map of what an area's snow lies on ("cx_core::alloy::pass::env::snow_ground",
//! "managed/Framework/RustHost.SnowGround.cs").
//!
//! A map is a handle from [`cxrs_snow_ground_new`] to [`cxrs_snow_ground_free`]. It is fed, closed, and then worked on a few rows a frame until
//! [`cxrs_snow_ground_pixels`] has it. Every call takes a null handle, and is the frame's.

use alloc::boxed::Box;

use cx_core::alloy::pass::env::snow_ground::{Face, SnowGround, Tile, stands, word};

use super::fluid_water::slice_from_raw;

/// The largest file read for a map.
const FILE_MAX: usize = 1 << 23;

/// # Safety
/// `map` is null or a handle nobody else has in use.
unsafe fn of<'a>(map: *mut SnowGround) -> Option<&'a mut SnowGround> {
    // SAFETY: the caller's contract.
    if map.is_aligned() { unsafe { map.as_mut() } } else { None }
}

/// A map for an area of `w` by `h` tiles, or null for a size that no area has or without the memory for it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_snow_ground_new(w: i32, h: i32) -> *mut SnowGround {
    SnowGround::new(w, h).map_or(core::ptr::null_mut(), |map| Box::into_raw(Box::new(map)))
}

/// # Safety
/// As [`of`]; the handle is gone after it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_free(map: *mut SnowGround) {
    if !map.is_null() && map.is_aligned() {
        // SAFETY: it came from a box, and the caller lets go of it.
        drop(unsafe { Box::from_raw(map) });
    }
}

/// "surfacemat.2da", ahead of the faces. Without it the game's own counts.
///
/// # Safety
/// As [`of`]; `bytes` holds `len` bytes, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_surfaces(map: *mut SnowGround, bytes: *const u8, len: u32) {
    // SAFETY: the caller's contract.
    if let (Some(map), Some(file)) = unsafe { (of(map), slice_from_raw(bytes, (len as usize).min(FILE_MAX))) } {
        map.surfaces(file);
    }
}

/// The area's ".set" file, ahead of its tiles: how many places for doors it has.
///
/// # Safety
/// As [`cxrs_snow_ground_surfaces`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_tileset(map: *mut SnowGround, bytes: *const u8, len: u32) -> u32 {
    // SAFETY: the caller's contract.
    match unsafe { (of(map), slice_from_raw(bytes, (len as usize).min(FILE_MAX))) } {
        (Some(map), Some(file)) => map.tileset(file) as u32,
        _ => 0,
    }
}

/// What the name of a tile's side or corner says, for [`Tile`].
///
/// # Safety
/// `name` holds `len` bytes, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_word(name: *const u8, len: u32) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { slice_from_raw(name, len as usize) }.map_or(0, word)
}

/// The tile at `x`, `y`.
///
/// # Safety
/// As [`of`]; `tile` is null or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_tile(map: *mut SnowGround, x: i32, y: i32, tile: *const Tile) {
    if !tile.is_aligned() {
        return;
    }
    // SAFETY: the caller's contract.
    if let (Some(map), Some(tile)) = unsafe { (of(map), tile.as_ref()) } {
        map.tile(x, y, *tile);
    }
}

/// Faces of the walkmesh, in any order.
///
/// # Safety
/// As [`of`]; `faces` holds `n`, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_faces(map: *mut SnowGround, faces: *const Face, n: u32) {
    // SAFETY: the caller's contract.
    if let (Some(map), Some(faces)) = unsafe { (of(map), slice_from_raw(faces, n as usize)) } {
        map.faces(faces);
    }
}

/// Faces drawn with a material that holds `holds` of the snow open ground does.
///
/// # Safety
/// As [`cxrs_snow_ground_faces`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_marks(map: *mut SnowGround, faces: *const Face, n: u32, holds: f32) {
    // SAFETY: the caller's contract.
    if let (Some(map), Some(faces)) = unsafe { (of(map), slice_from_raw(faces, n as usize)) } {
        map.marks(faces, holds);
    }
}

/// A flame that always burns there.
///
/// # Safety
/// As [`of`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_fire(map: *mut SnowGround, x: f32, y: f32, z: f32) {
    // SAFETY: the caller's contract.
    if let Some(map) = unsafe { of(map) } {
        map.fire([x, y, z]);
    }
}

/// The map has all it needs.
///
/// # Safety
/// As [`of`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_close(map: *mut SnowGround) {
    // SAFETY: the caller's contract.
    if let Some(map) = unsafe { of(map) } {
        map.close();
    }
}

/// The pattern of the drifts ([`SnowGround::look`]): 1 when it is another one, and there is work again.
///
/// # Safety
/// As [`of`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_look(
    map: *mut SnowGround,
    seed_a: u32,
    seed_b: u32,
    wind_a: f32,
    wind_b: f32,
    mix: f32,
    x: f32,
    y: f32,
) -> u8 {
    // SAFETY: the caller's contract.
    unsafe { of(map) }.is_some_and(|map| map.look([seed_a, seed_b], [wind_a, wind_b], mix, [x, y])).into()
}

/// `rows` rows of work. 1 once the map is whole.
///
/// # Safety
/// As [`of`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_step(map: *mut SnowGround, rows: u32) -> u8 {
    // SAFETY: the caller's contract.
    unsafe { of(map) }.is_some_and(|map| map.step(rows as usize)).into()
}

/// [`SnowGround::stands`] at a place; open ground's without a map.
///
/// # Safety
/// As [`of`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_stands(map: *mut SnowGround, x: f32, y: f32, cover: f32, full_m: f32, roads: f32) -> f32 {
    // SAFETY: the caller's contract.
    unsafe { of(map) }.map_or_else(|| stands(1.0, 0.5, 0.0, cover, full_m), |map| map.stands([x, y], cover, full_m, roads))
}

/// A whole map.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Shown {
    /// [`SnowGround::lies`].
    pub lies: [f32; 4],
    /// Texels of a side.
    pub side: u32,
}

/// The whole map, `shown.side` texels of four bytes either way, rows from the south; null, and a side of 0, while it is not. Good until
/// the next call.
///
/// # Safety
/// As [`of`]; `shown` is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_snow_ground_pixels(map: *mut SnowGround, shown: *mut Shown) -> *const u8 {
    // SAFETY: the caller's contract.
    let map = unsafe { of(map) };
    let whole = map.as_deref().and_then(|map| Some((map.pixels()?.as_ptr(), Shown { lies: map.lies(), side: map.side() as u32 })));
    let (pixels, is) = whole.unwrap_or((core::ptr::null(), Shown::default()));
    if !shown.is_null() && shown.is_aligned() {
        // SAFETY: the caller's contract.
        unsafe { shown.write(is) };
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::ptr::{null, null_mut};

    #[test]
    fn a_map_from_first_to_last_call() {
        let floor = |z: f32| Face { p: [[0.0, 0.0, z], [20.0, 0.0, z], [0.0, 20.0, z]], surface: 1 };
        // SAFETY: the handle and the slices are this test's own.
        unsafe {
            let map = cxrs_snow_ground_new(1, 1);
            assert!(!map.is_null());
            cxrs_snow_ground_surfaces(map, null(), 0);
            let set = b"[TILE0DOOR0]\nX=1\nY=2\n";
            assert_eq!(cxrs_snow_ground_tileset(map, set.as_ptr(), set.len() as u32), 1);
            let road = cxrs_snow_ground_word(b"Road".as_ptr(), 4);
            cxrs_snow_ground_tile(map, 0, 0, &Tile { id: 0, turns: 0, sides: [road; 4], corners: [0; 4] });
            cxrs_snow_ground_faces(map, [floor(0.0)].as_ptr(), 1);
            cxrs_snow_ground_marks(map, [floor(0.0)].as_ptr(), 1, 0.5);
            cxrs_snow_ground_fire(map, 2.0, 2.0, 0.2);
            assert_eq!(cxrs_snow_ground_step(map, 100_000), 0, "it is still fed");
            cxrs_snow_ground_close(map);
            assert_eq!(cxrs_snow_ground_look(map, 1, 2, 1.0, 2.0, 0.5, 3.0, 4.0), 1);
            assert_eq!(cxrs_snow_ground_look(map, 1, 2, 1.0, 2.0, 0.5, 3.0, 4.0), 0);
            let mut shown = Shown { side: 7, ..Shown::default() };
            assert!(cxrs_snow_ground_step(map, 1) == 0 && cxrs_snow_ground_pixels(map, &mut shown).is_null() && shown.side == 0);
            assert_eq!(cxrs_snow_ground_step(map, 100_000), 1);
            assert!(cxrs_snow_ground_stands(map, -900.0, 15.0, 1.0, 0.1, 1.0) > 0.05 && cxrs_snow_ground_stands(null_mut(), 1.0, 1.0, 1.0, 0.1, 1.0) > 0.05);
            let bytes = cxrs_snow_ground_pixels(map, &mut shown);
            let (margin, texels) = if cfg!(miri) { (2, 1) } else { (20, 3) };
            let (metres, corner) = (10 + 2 * margin, -margin as f32);
            let side = (metres * texels) as usize;
            assert_eq!((shown.side as usize, shown.lies), (side, [corner, corner, 1.0 / metres as f32, 1.0]));
            let middle = core::slice::from_raw_parts(bytes.add(4 * (side / 2 * side + side / 2)), 4);
            assert!(middle[0] < 160, "the crossing in the middle of its tile: {middle:?}");
            assert!(!cxrs_snow_ground_pixels(map, null_mut()).is_null());
            cxrs_snow_ground_free(map);
        }
    }

    #[test]
    fn a_bad_pointer_is_nothing() {
        // SAFETY: every pointer is null or misaligned, and read by none.
        unsafe {
            assert!(cxrs_snow_ground_new(0, 9).is_null());
            let mut odd = MisalignedBuf::<1024>::zeroed();
            for map in [null_mut(), odd.mut_ptr::<SnowGround>()] {
                cxrs_snow_ground_surfaces(map, null(), 9);
                cxrs_snow_ground_tile(map, 0, 0, null());
                cxrs_snow_ground_faces(map, null(), 3);
                cxrs_snow_ground_marks(map, null(), 3, 0.5);
                cxrs_snow_ground_fire(map, 0.0, 0.0, 0.0);
                cxrs_snow_ground_close(map);
                assert_eq!(cxrs_snow_ground_tileset(map, null(), 9), 0);
                assert_eq!(cxrs_snow_ground_look(map, 0, 0, 0.0, 0.0, 0.0, 0.0, 0.0), 0);
                assert_eq!(cxrs_snow_ground_step(map, 9), 0);
                assert!(cxrs_snow_ground_pixels(map, null_mut()).is_null());
                cxrs_snow_ground_free(map);
            }
            assert_eq!(cxrs_snow_ground_word(null(), 4), 0);
            let map = cxrs_snow_ground_new(1, 1);
            cxrs_snow_ground_faces(map, odd.ptr::<Face>(), 1);
            cxrs_snow_ground_tile(map, 0, 0, odd.ptr::<Tile>());
            cxrs_snow_ground_free(map);
        }
    }
}
