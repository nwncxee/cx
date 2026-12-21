//! The precipitation cull's C ABI (`cx_alloy::weather`), for the shim's `AlloyRenderer.VkWeather`: the stage and
//! buffers begun, the cull recorded over the bindings the shim filled, the fall step, a landed sample, and the period
//! line's figure.
//!
//! **Thread:** every export is the game thread's. Three calls a frame at most, none per draw.

use cx_alloy::weather::{WEATHER, WeatherBegin, WeatherOut};
use cx_core::alloy::pass::weather::CMD_WORDS;
use cx_vk::Device;

use super::pass::{dev_in, out_ok};
use super::pass_fog::{FogBindSet, set_in};

const FAILED: u8 = cx_alloy::status::FAILED;

/// The stage and the buffers on `dev` (`WeatherState::begin`), answered in `*out` (its status also returned):
/// `READY` with the buffers' ids, load the `out.need` slot, make room and begin again with `last_try`, or nothing
/// falls on the compute path. `FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_weather_begin(dev: *const Device, last_try: u8, out: *mut WeatherBegin) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return FAILED };
    if !out_ok(out) {
        return FAILED;
    }
    let mut o = WeatherBegin::default();
    WEATHER.lock().begin(d, last_try != 0, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Records the cull of `count` lattice points over `fall` and of `drips` over `drip` into the shared encoder;
/// `RECORDED` with the bytes for `cxrs_alloy_take` and, on a sampled frame, the generation to hand back to
/// [`cxrs_alloy_weather_sampled`] once the list has run. `FAILED` for a bad argument.
///
/// # Safety
/// `fall` and `drip` as [`set_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_weather_record(
    fall: *const FogBindSet,
    drip: *const FogBindSet,
    count: i32,
    drips: i32,
    out: *mut WeatherOut,
) -> u8 {
    if !out_ok(out) {
        return FAILED;
    }
    let (Some(f), Some(d)) = (unsafe { set_in(fall) }, unsafe { set_in(drip) }) else { return FAILED };
    let mut o = WeatherOut::default();
    WEATHER.lock().record(&f, &d, count, drips, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// This frame's fall step (`WeatherState::step`): metres the field fell at speed 1 since the last frame's cull, the
/// phase `now` wrapping at `wrap`; 0 unless a cull ran then and `culls` now.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_weather_step(now: f64, wrap: f64, culls: u8) -> f32 {
    WEATHER.lock().step(now, wrap, culls != 0)
}

/// Nothing falls this frame: no step next frame, and no cull figure in the period line.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_weather_quiet() {
    WEATHER.lock().quiet();
}

/// A sampled cull's list ran (`ran`) and its commands read back into `words[0..10]` (null when the list did not
/// run or the read failed): the figure and, once, the record cap's line.
///
/// # Safety
/// `words` is null or valid for ten `u32` reads and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_weather_sampled(generation: i32, words: *const [u32; CMD_WORDS]) {
    let w = if words.is_null() || !words.is_aligned() { None } else { Some(unsafe { words.read() }) };
    WEATHER.lock().sampled(generation, w.as_ref());
}

/// The period line's cull figure into `out[0..2]`: drops the fall kept and the lattice points it walked (0: none).
///
/// # Safety
/// `out` writable for two `u32` and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_weather_kept(out: *mut [u32; 2]) {
    if out_ok(out) {
        let (k, w) = WEATHER.lock().kept();
        unsafe { out.write([k, w]) };
    }
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `WeatherBegin`, 1 `WeatherOut`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_weather_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<WeatherBegin>(),
        1 => size_of::<WeatherOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let mut b = WeatherBegin::default();
        let mut o = WeatherOut::default();
        assert_eq!(unsafe { cxrs_alloy_weather_begin(core::ptr::null(), 1, &mut b) }, FAILED);
        assert_eq!(unsafe { cxrs_alloy_weather_record(core::ptr::null(), core::ptr::null(), 1, 0, &mut o) }, FAILED);
        unsafe { cxrs_alloy_weather_sampled(-1, core::ptr::null()) };
        unsafe { cxrs_alloy_weather_kept(core::ptr::null_mut()) };
        assert_eq!([cxrs_alloy_weather_abi_size(0), cxrs_alloy_weather_abi_size(1), cxrs_alloy_weather_abi_size(2)], [16, 16, 0]);
    }
}
