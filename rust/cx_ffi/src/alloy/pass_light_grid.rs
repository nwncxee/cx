//! The light grid's C ABI (`cx_alloy::light_grid`), for the shim's `AlloyRenderer.VkClusters` and `VkLightVolume`:
//! the froxel build begun and recorded, the volume made or kept and filled. Every answer carries the
//! [`LightGridView`] the shim mirrors, so a lit pass reading the table's ids makes no call.
//!
//! **Thread:** every export is the game thread's. Four calls a frame at most, none per draw.

use cx_alloy::light_grid::{ClusterFrame, LIGHT_GRID, LightGridOut, LightGridView, VolumeFrame};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};
use super::pass_fog::{FogBindSet, set_in};

const FAILED: u8 = cx_alloy::status::FAILED;

/// `n` floats at `p`: 0 accepts null; else non-null and aligned.
///
/// # Safety
/// When accepted, `p` is valid for reads of `n` floats for `'a`.
unsafe fn floats<'a>(p: *const f32, n: i32) -> Option<&'a [f32]> {
    let n = usize::try_from(n).ok()?;
    if n == 0 {
        return Some(&[]);
    }
    if p.is_null() || !p.is_aligned() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(p, n) })
}

/// Writes `o` with the view now, returns its status.
///
/// # Safety
/// `out` passed [`out_ok`].
unsafe fn answer(out: *mut LightGridOut, mut o: LightGridOut, view: LightGridView) -> u8 {
    o.view = view;
    unsafe { out.write(o) };
    o.status
}

/// The froxel build's first call each frame (`LightGridState::cluster_begin`). `FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_light_grid_cluster_begin(
    dev: *const Device,
    frame: *const ClusterFrame,
    out: *mut LightGridOut,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = LightGridOut::default();
    let mut s = LIGHT_GRID.lock();
    s.cluster_begin(d, &f, &mut o);
    unsafe { answer(out, o, s.view()) }
}

/// The build over the bindings the shim filled, with `CasterPass.CubeDynSphere` (`n` floats) at its generation
/// (`LightGridState::cluster_record`). `FAILED` for a bad argument.
///
/// # Safety
/// `set` as [`set_in`]; `movers` as [`floats`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_light_grid_cluster_record(
    set: *const FogBindSet,
    movers: *const f32,
    n: i32,
    movers_gen: i32,
    out: *mut LightGridOut,
) -> u8 {
    if !out_ok(out) {
        return FAILED;
    }
    let (Some(b), Some(m)) = (unsafe { set_in(set) }, unsafe { floats(movers, n) }) else { return FAILED };
    let mut o = LightGridOut::default();
    let mut s = LIGHT_GRID.lock();
    s.cluster_record(&b, m, movers_gen, &mut o);
    unsafe { answer(out, o, s.view()) }
}

/// This frame's volume (`LightGridState::volume`). `FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_light_grid_volume(dev: *const Device, frame: *const VolumeFrame, out: *mut LightGridOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = LightGridOut::default();
    let mut s = LIGHT_GRID.lock();
    s.volume(d, &f, &mut o);
    unsafe { answer(out, o, s.view()) }
}

/// The volume's fill over the bindings the shim filled (`LightGridState::fill`). `FAILED` for a bad argument.
///
/// # Safety
/// `set` as [`set_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_light_grid_fill(set: *const FogBindSet, out: *mut LightGridOut) -> u8 {
    if !out_ok(out) {
        return FAILED;
    }
    let Some(b) = (unsafe { set_in(set) }) else { return FAILED };
    let mut o = LightGridOut::default();
    let mut s = LIGHT_GRID.lock();
    s.fill(&b, &mut o);
    unsafe { answer(out, o, s.view()) }
}

/// Destroys the light grid's table, volume and pipelines on `dev` (`LightGridState::release`). `FAILED` for a bad
/// argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_light_grid_release(dev: *const Device, out: *mut LightGridOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if !out_ok(out) {
        return FAILED;
    }
    let mut s = LIGHT_GRID.lock();
    s.release(d);
    unsafe { answer(out, LightGridOut::default(), s.view()) }
}

/// The mirrors' sizes, which the shim checks against its own: 0 `ClusterFrame`, 1 `VolumeFrame`, 2 `LightGridOut`,
/// 3 `LightGridView`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_light_grid_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<ClusterFrame>(),
        1 => size_of::<VolumeFrame>(),
        2 => size_of::<LightGridOut>(),
        3 => size_of::<LightGridView>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let c = ClusterFrame::default();
        let v = VolumeFrame::default();
        let mut o = LightGridOut::default();
        let null = core::ptr::null_mut();
        assert_eq!(unsafe { cxrs_alloy_light_grid_cluster_begin(core::ptr::null(), &c, &mut o) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_light_grid_volume(core::ptr::null(), &v, &mut o) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_light_grid_fill(core::ptr::null(), &mut o) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_light_grid_release(core::ptr::null(), &mut o) }, FAILED);
        let set = FogBindSet {
            uniforms: core::ptr::null(),
            storage: core::ptr::null(),
            sampled: core::ptr::null(),
            storage_images: core::ptr::null(),
            nu: 0,
            ns: 0,
            nt: 0,
            ni: 0,
        };
        assert_eq!(unsafe { cxrs_alloy_light_grid_fill(&set, null) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_light_grid_cluster_record(&set, core::ptr::null(), 4, 0, &mut o) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_light_grid_cluster_record(&set, core::ptr::null(), -1, 0, &mut o) }, FAILED);
    }

    #[test]
    fn abi_sizes_match_the_mirrors() {
        assert_eq!((0..5u8).map(|w| cxrs_alloy_light_grid_abi_size(w)).collect::<std::vec::Vec<_>>(), [48, 72, 40, 32, 0]);
    }
}
