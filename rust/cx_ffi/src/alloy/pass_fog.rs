//! The volumetric fog's C ABI (`cx_alloy::fog`), for the shim's `AlloyRenderer.VkFog`: begin a frame (the
//! volumes and the terms), record it over the bindings the shim filled, read what the fogged passes sample, the
//! history's edges, the period stats, and the goldens' stand-in.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::fog::{FOG, FogBegin, FogFrame, FogOut, FogTerms, FogView, Knobs};
use cx_core::alloy::pass::lighting::{SKY_END_KEEP, SKY_END_SET, scene_fog_end_sky, scene_fog_skyfade_tint};
use cx_vk::Device;
use cx_vk::error::TextOut;
use cx_vk::execute::encode::Bindings;
use cx_vk::types::{BufferBinding, ImageBinding, ImageId};

use super::pass::{bytes_out, dev_in, out_ok};

/// One descriptor set's bindings as the shim filled them from a stage's reflection (C# mirror
/// `RustAlloyFogBindSet`): four arrays and their counts; a zero count accepts a null pointer.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct FogBindSet {
    pub uniforms: *const BufferBinding,
    pub storage: *const BufferBinding,
    pub sampled: *const ImageBinding,
    pub storage_images: *const ImageBinding,
    pub nu: u32,
    pub ns: u32,
    pub nt: u32,
    pub ni: u32,
}

/// `n` items at `p`: 0 accepts null; else non-null and aligned.
///
/// # Safety
/// When accepted, `p` is valid for reads of `n` items for `'a`.
unsafe fn items<'a, T>(p: *const T, n: u32) -> Option<&'a [T]> {
    if n == 0 {
        return Some(&[]);
    }
    if p.is_null() || !p.is_aligned() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(p, n as usize) })
}

/// # Safety
/// `s` readable and aligned, its arrays as [`items`].
pub(crate) unsafe fn set_in<'a>(s: *const FogBindSet) -> Option<Bindings<'a>> {
    if s.is_null() || !s.is_aligned() {
        return None;
    }
    let s = unsafe { s.read() };
    Some(Bindings {
        uniforms: unsafe { items(s.uniforms, s.nu) }?,
        storage: unsafe { items(s.storage, s.ns) }?,
        sampled: unsafe { items(s.sampled, s.nt) }?,
        storage_images: unsafe { items(s.storage_images, s.ni) }?,
    })
}

/// Starts the frame with the live knobs: last frame's retired sum goes, the volumes are made or kept, the terms
/// worked out. Answers in `*out` (its status also returned): `cx_alloy::status::READY` (write the blocks from
/// `out.terms`, bind `out.cur`/`out.prev`/`out.total`, then [`cxrs_alloy_fog_record`]), load the `out.need`
/// slots, make room and begin again with `last_try`, or nothing this frame. `FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fog_begin(dev: *const Device, frame: *const FogFrame, out: *mut FogBegin) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = FogBegin::default();
    FOG.lock().begin(d, &f, &Knobs::live(), &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Records the ready frame's two stages over `light` and `sum` into the shared encoder; `RECORDED` with the
/// bytes for `cxrs_alloy_take`. `FAILED` for a bad argument (the frame stays unrecorded).
///
/// # Safety
/// `light` and `sum` as [`set_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fog_record(light: *const FogBindSet, sum: *const FogBindSet, out: *mut FogOut) -> u8 {
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let (Some(l), Some(s)) = (unsafe { set_in(light) }, unsafe { set_in(sum) }) else {
        return cx_alloy::status::FAILED;
    };
    let mut o = FogOut::default();
    FOG.lock().record(&l, &s, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// What the fogged passes sample now.
///
/// # Safety
/// `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fog_view(out: *mut FogView) {
    if out_ok(out) {
        let v = FOG.lock().view();
        unsafe { out.write(v) };
    }
}

/// This frame's terms without a device (the Air self-checks compare two): the clocks step as a build's would.
/// 1 when a volume would build, 0 otherwise or for a bad argument.
///
/// # Safety
/// `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fog_prepare(frame: *const FogFrame, out: *mut FogTerms) -> u8 {
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return 0;
    }
    let f = unsafe { frame.read() };
    let mut t = FogTerms::default();
    let r = FOG.lock().prepare(&f, &Knobs::live(), &mut t);
    unsafe { out.write(t) };
    u8::from(r)
}

/// The froxel grid's near, far and log(far / near) for a view whose far plane is `far`, `eye_to_player` metres
/// from the player (negative: no player), into `out[0..3]`.
///
/// # Safety
/// `out` writable for three floats and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fog_grid_z(far: f32, eye_to_player: f32, out: *mut [f32; 3]) {
    if out_ok(out) {
        unsafe { out.write(cx_core::alloy::pass::lighting::fog_grid_z(far, eye_to_player)) };
    }
}

/// An area edge: no history, nothing built.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_fog_revoke() {
    FOG.lock().revoke();
}

/// A context edge: the build counter and the area's history start over.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_fog_forget_history() {
    FOG.lock().forget_history();
}

/// Sets the history flag (a self-check's setup, put back after).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_fog_set_history(on: u8) {
    FOG.lock().set_history(on != 0);
}

/// One move-back follow over four caller-held volumes on caller-held `*seen`: the move-back golden drives the
/// pass's check with it. 1 when it dropped the history, 0 otherwise or for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `seen` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fog_follow(dev: *const Device, a: u32, b: u32, c: u32, d: u32, seen: *mut i32) -> u8 {
    let Some(dv) = (unsafe { dev_in(dev) }) else { return 0 };
    if !out_ok(seen) {
        return 0;
    }
    let mut n = unsafe { seen.read() };
    let r = FOG.lock().follow_ids(dv, &mut n, &[ImageId(a), ImageId(b), ImageId(c), ImageId(d)]);
    unsafe { seen.write(n) };
    u8::from(r)
}

/// A golden's own sum of `d` slices stands in until the next begin; 0 takes it away.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_fog_fixture(total: u32, d: i32) {
    FOG.lock().fixture(ImageId(total), d);
}

/// The `[alloy]` period clause over `frames` into `buf` (UTF-8, truncated at `cap`); returns the full length,
/// 0 while the mode is off and no rain asked for the veil. Starts the count over.
///
/// # Safety
/// `buf` valid for writes of `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_fog_stats(frames: i32, enabled: u8, w: i32, h: i32, d: i32, buf: *mut u8, cap: usize) -> usize {
    let Some(b) = (unsafe { bytes_out(buf, cap) }) else { return 0 };
    let mut t = TextOut::new(b);
    FOG.lock().stats(frames, enabled != 0, (w, h, d), &mut t);
    t.total()
}

/// `SceneFog`'s sky inputs for the skyfade band (C# mirror `RustAlloySceneSkyIn`): the author's display-space
/// fog colour, the volume's linear horizon (read when `has_horizon`), the staged linear sky, the storm's tint
/// and flash, and the dials.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct SceneSkyIn {
    pub fog: [f32; 3],
    pub horizon: [f32; 3],
    pub sky: [f32; 3],
    pub storm_tint: [f32; 3],
    pub flash_fog: [f32; 3],
    pub sky_mix: f32,
    pub storm_strength: f32,
    pub flash_now: f32,
    pub has_horizon: u8,
    pub have_sky: u8,
    pub blind: u8,
    pub _pad: u8,
}

/// The skyfade band's display colour into `rgb[0..3]` (`scene_fog_skyfade_tint`); a null or misaligned
/// pointer writes nothing.
///
/// # Safety
/// `inp` is null or valid for one read; `rgb` is null or valid for three `f32` writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_scene_fog_skyfade_tint(inp: *const SceneSkyIn, rgb: *mut f32) {
    if inp.is_null() || !inp.is_aligned() || rgb.is_null() || !rgb.is_aligned() {
        return;
    }
    // SAFETY: non-null and aligned, valid for one read by the caller's contract
    let s = unsafe { *inp };
    let c = scene_fog_skyfade_tint(
        s.fog,
        if s.has_horizon != 0 { Some(s.horizon) } else { None },
        s.sky_mix,
        s.have_sky != 0,
        s.blind != 0,
        s.sky,
        s.storm_tint,
        s.flash_fog,
        s.storm_strength,
        s.flash_now,
    );
    // SAFETY: non-null and aligned, valid for three writes by the caller's contract
    unsafe {
        rgb.write(c.x);
        rgb.add(1).write(c.y);
        rgb.add(2).write(c.z);
    }
}

/// A frame's sky accounting closed (`scene_fog_end_sky`): 0 keep, 1 clear, 2 set with the mean in
/// `mean[0..3]`; a null or misaligned `mean` reads as keep.
///
/// # Safety
/// `mean` is null or valid for three `f32` writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_scene_fog_end_sky(x: f32, y: f32, z: f32, w: f32, mean: *mut f32) -> u8 {
    if mean.is_null() || !mean.is_aligned() {
        return SKY_END_KEEP;
    }
    let mut m = [0.0f32; 3];
    let r = scene_fog_end_sky([x, y, z], w, &mut m);
    if r == SKY_END_SET {
        // SAFETY: non-null and aligned, valid for three writes by the caller's contract
        unsafe {
            mean.write(m[0]);
            mean.add(1).write(m[1]);
            mean.add(2).write(m[2]);
        }
    }
    r
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `FogFrame`, 1 `FogTerms`, 2 `FogBegin`,
/// 3 `FogOut`, 4 `FogView`, 5 `FogBindSet`, 6 `SceneSkyIn`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_fog_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<FogFrame>(),
        1 => size_of::<FogTerms>(),
        2 => size_of::<FogBegin>(),
        3 => size_of::<FogOut>(),
        4 => size_of::<FogView>(),
        5 => size_of::<FogBindSet>(),
        6 => size_of::<SceneSkyIn>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = FogFrame::default();
        let mut b = FogBegin::default();
        let mut o = FogOut::default();
        assert_eq!(unsafe { cxrs_alloy_fog_begin(core::ptr::null(), &f, &mut b) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_fog_record(core::ptr::null(), core::ptr::null(), &mut o) }, cx_alloy::status::FAILED);
        let bad = FogBindSet {
            uniforms: core::ptr::null(),
            storage: core::ptr::null(),
            sampled: core::ptr::null(),
            storage_images: core::ptr::null(),
            nu: 1,
            ns: 0,
            nt: 0,
            ni: 0,
        };
        assert_eq!(unsafe { cxrs_alloy_fog_record(&bad, &bad, &mut o) }, cx_alloy::status::FAILED, "a count over null");
        unsafe { cxrs_alloy_fog_view(core::ptr::null_mut()) };
        assert_eq!(unsafe { cxrs_alloy_fog_stats(1, 1, 1, 1, 1, core::ptr::null_mut(), 4) }, 0);
        assert_eq!(unsafe { cxrs_alloy_fog_follow(core::ptr::null(), 1, 2, 3, 4, core::ptr::null_mut()) }, 0);
        assert_eq!(
            (0..7u8).map(|w| cxrs_alloy_fog_abi_size(w)).collect::<std::vec::Vec<_>>(),
            [312, 360, 376, 12, 160, 48, 76]
        );
        assert_eq!(cxrs_alloy_fog_abi_size(7), 0);
        assert_eq!(unsafe { cxrs_alloy_scene_fog_end_sky(0.1, 0.1, 0.1, 1.0, core::ptr::null_mut()) }, 0);
        unsafe { cxrs_alloy_scene_fog_skyfade_tint(core::ptr::null(), core::ptr::null_mut()) };
        let mut rgb = [0.0f32; 3];
        let s = SceneSkyIn { fog: [0.5, 0.25, 0.125], storm_tint: [1.0; 3], ..SceneSkyIn::default() };
        unsafe { cxrs_alloy_scene_fog_skyfade_tint(&s, rgb.as_mut_ptr()) };
        assert_eq!(rgb, [0.5, 0.25, 0.125]);
    }
}
