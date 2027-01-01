//! C ABI for the sky engine's session owner (`rust/cx_host/src/services/alloy/sky_engine.rs`): the server's `sky.*`
//! policy lines in, the packed sky block (`cx_se_block.glsl`'s `cxSkyV`) out.

use cx_core::alloy::sky::world::close_fog;
use cx_core::alloy::sky::{Report, SKY_FLOATS, World};
use cx_core::alloy::sky::lightning::{Placement, StormIn, StormOut, StrikeFeed};
use cx_host::services::alloy::sky_engine::{
    sky_storm_tick, sky_strike_feed, sky_strike_place,
    sky_apply, sky_clear, sky_driver_on, sky_engine_on, sky_fail, sky_failed, sky_load_looks, sky_local,
    sky_local_clear, sky_local_scene, sky_looks, sky_looks_report, sky_pack, sky_release, sky_set_clouds, sky_set_mode, sky_status,
    sky_report, sky_unfail, sky_world,
};

use crate::{bytes_from_raw, ranges_disjoint};

/// Copies `src` into `buf` up to `cap` bytes and returns `src`'s full length, so a short buffer can be grown.
#[inline]
pub(crate) unsafe fn write_out(src: &[u8], buf: *mut u8, cap: usize) -> usize {
    if !buf.is_null() && cap > 0 && !src.is_empty() {
        let n = src.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), buf, n) };
    }
    src.len()
}

/// One line in, through `apply`: 0 when it was taken, else the refusal's length with as much as fits in `err_buf`.
///
/// # Safety
/// As [`cxrs_sky_apply`].
pub(crate) unsafe fn line_in(
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
    err_buf: *mut u8,
    err_cap: usize,
    apply: impl FnOnce(&str, &str) -> Result<(), alloc::string::String>,
) -> usize {
    if !ranges_disjoint(err_buf, err_cap, key_ptr, key_len) || !ranges_disjoint(err_buf, err_cap, val_ptr, val_len) {
        return unsafe { write_out(b"sky: the error buffer overlaps the line", core::ptr::null_mut(), 0) };
    }
    let key = unsafe { bytes_from_raw(key_ptr, key_len) };
    let val = unsafe { bytes_from_raw(val_ptr, val_len) };
    let (Ok(key), Ok(val)) = (core::str::from_utf8(key), core::str::from_utf8(val)) else {
        return unsafe { write_out(b"sky: the line is not UTF-8", err_buf, err_cap) };
    };
    match apply(key, val) {
        Ok(()) => 0,
        Err(reason) => unsafe { write_out(reason.as_bytes(), err_buf, err_cap) },
    }
}

/// Apply one of the server's `sky.*` policy lines (UTF-8 key and value) at monotonic second `now_sec`. Returns 0
/// when it was taken; otherwise the refusal's length in bytes, with as much of the refusal as fits written to
/// `err_buf`.
///
/// # Safety
/// `key_ptr`/`val_ptr` must be valid for reads of `key_len`/`val_len` bytes and `err_buf` (when not null) for
/// writes of `err_cap` bytes, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_apply(
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
    now_sec: f64,
    err_buf: *mut u8,
    err_cap: usize,
) -> usize {
    unsafe { line_in(key_ptr, key_len, val_ptr, val_len, err_buf, err_cap, |k, v| sky_apply(k, v, now_sec)) }
}

/// The player's own line (`/sky key=value`), as [`cxrs_sky_apply`]; an empty value drops the local line.
///
/// # Safety
/// As [`cxrs_sky_apply`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_local(
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
    now_sec: f64,
    err_buf: *mut u8,
    err_cap: usize,
) -> usize {
    unsafe { line_in(key_ptr, key_len, val_ptr, val_len, err_buf, err_cap, |k, v| sky_local(k, v, now_sec)) }
}

/// The player's chat forms (`/sky sun 180 30`): a UTF-8 JSON object of `sky.scene` fields merged into the local
/// `sky.scene` line, the fields it names replaced and the rest kept. Returns as [`cxrs_sky_apply`].
///
/// # Safety
/// `val_ptr` must be valid for reads of `val_len` bytes and `err_buf` (when not null) for writes of `err_cap` bytes,
/// for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_local_scene(
    val_ptr: *const u8,
    val_len: usize,
    now_sec: f64,
    err_buf: *mut u8,
    err_cap: usize,
) -> usize {
    const KEY: &[u8] = b"sky.scene";
    unsafe { line_in(KEY.as_ptr(), KEY.len(), val_ptr, val_len, err_buf, err_cap, |_, v| sky_local_scene(v, now_sec)) }
}

/// `/sky clear`: every local line dropped.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sky_local_clear() {
    sky_local_clear();
}

/// `sky.engine`: 0 auto, 1 on, 2 off (anything else is auto). Lifts the build-failure latch.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sky_set_mode(mode: u8) {
    sky_set_mode(mode);
}

/// `sky.clouds`: 0 low, 1 normal, 2 high, 3 photo (anything past it is photo).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sky_set_clouds(quality: u8) {
    sky_set_clouds(quality);
}

/// The engine program failed to build: 1 latches the old sky in, 0 lifts the latch (a new device).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sky_set_failed(failed: u8) {
    if failed != 0 { sky_fail() } else { sky_unfail() }
}

/// 1 while the build-failure latch holds.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sky_failed() -> u8 {
    sky_failed() as u8
}

/// 1 when the engine draws the sky this frame (the switch, the driver and the latch together).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sky_engine_on() -> u8 {
    sky_engine_on() as u8
}

/// Release every `sky.*` key under the UTF-8 `prefix` (ASCII case ignored; empty releases all). Not UTF-8: nothing.
///
/// # Safety
/// `prefix_ptr` must be valid for reads of `prefix_len` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_release(prefix_ptr: *const u8, prefix_len: usize) {
    if let Ok(prefix) = core::str::from_utf8(unsafe { bytes_from_raw(prefix_ptr, prefix_len) }) {
        sky_release(prefix);
    }
}

/// Policy cleared: every server `sky.*` key released (driver off); the player's own lines stand.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sky_clear() {
    sky_clear();
}

/// 1 when the server drives the sky (`sky.driver=server`).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sky_driver_on() -> u8 {
    sky_driver_on() as u8
}

/// The block's length in floats (4 per `vec4`): the least `cxrs_sky_pack` writes into.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sky_block_floats() -> u32 {
    SKY_FLOATS as u32
}

/// Write the whole sky block for monotonic second `now_sec` into `out`. Returns 0 (and writes nothing) when `out` is
/// null, misaligned or shorter than `cxrs_sky_block_floats`. Allocates nothing.
///
/// # Safety
/// `out` must be valid for writes of `len` floats for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_pack(now_sec: f64, out: *mut f32, len: usize) -> u8 {
    if out.is_null() || !out.is_aligned() || len < SKY_FLOATS || len > isize::MAX as usize / size_of::<f32>() {
        return 0;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(out, len) };
    sky_pack(now_sec, out) as u8
}

/// What the last drawn sky does to the world: light to add to the area's ambient, and how far one sees in its bank of
/// fog (0: no bank). Zeros while the engine does not draw. Allocates nothing.
///
/// # Safety
/// `out` must be null or valid for the write of one [`World`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_world(out: *mut World) {
    if !out.is_null() && out.is_aligned() {
        unsafe { out.write(sky_world()) };
    }
}

/// An area's fog (`fog`: start, end, amount) closed in to a bank in which one sees `see` metres.
///
/// # Safety
/// `fog` must be null or valid for reads and writes of three floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_close_fog(see: f32, fog: *mut f32) {
    if fog.is_null() || !fog.is_aligned() {
        return;
    }
    let f = unsafe { core::slice::from_raw_parts_mut(fog, 3) };
    (f[0], f[1], f[2]) = close_fog(see, f[0], f[1], f[2]);
}

/// 1 and the answer in `out` when the server has asked (`sky.report`) since the last call; 0 otherwise.
///
/// # Safety
/// `out` must be null or valid for the write of one [`Report`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_report(out: *mut Report) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    match sky_report() {
        Some(r) => {
            unsafe { out.write(r) };
            1
        }
        None => 0,
    }
}

/// One status line for `/sky`: returns its length in bytes, with as much as fits written to `buf`.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_status(now_sec: f64, buf: *mut u8, cap: usize) -> usize {
    let line = sky_status(now_sec);
    unsafe { write_out(line.as_bytes(), buf, cap) }
}

/// The looks, read again. `found` 0: the game's resources hold no `cx_skylooks.2da`, so CX's own looks apply and the
/// bytes are ignored. `found` 1: the `len` bytes at `ptr` are that file (none, or a null `ptr`, when it could not be
/// read, which refuses it whole and leaves only the look default). A held look stays held by id.
///
/// # Safety
/// `ptr` (when not null) must be valid for reads of `len` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_load_looks(ptr: *const u8, len: usize, found: u8) {
    if found == 0 {
        sky_load_looks(None);
    } else {
        sky_load_looks(Some(unsafe { bytes_from_raw(ptr, len) }));
    }
}

/// Where the looks came from and what was refused: a summary line, then one line per refusal naming the file, the row
/// and the column. Returns the text's length in bytes, with as much as fits written to `buf`.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_looks_report(buf: *mut u8, cap: usize) -> usize {
    let text = sky_looks_report();
    unsafe { write_out(text.as_bytes(), buf, cap) }
}

/// `/sky looks`: one line per look (`id: description`), \n between them. Returns the text's length in bytes, with as
/// much as fits written to `buf`.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_looks(buf: *mut u8, cap: usize) -> usize {
    let text = sky_looks();
    unsafe { write_out(text.as_bytes(), buf, cap) }
}

/// The sky owner is one per process: the tests that drive it through the C ABI (here and in `photo_mode.rs`) take
/// this first, so parallel `cargo test` cannot interleave their lines.
#[cfg(test)]
pub(crate) static SKY_TEST_LOCK: cx_host::platform::sync::SpinMutex<()> = cx_host::platform::sync::SpinMutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(key: &str, val: &str, now: f64) -> Result<(), String> {
        let mut err = [0u8; 256];
        let n = unsafe {
            cxrs_sky_apply(key.as_ptr(), key.len(), val.as_ptr(), val.len(), now, err.as_mut_ptr(), err.len())
        };
        if n == 0 { Ok(()) } else { Err(String::from_utf8_lossy(&err[..n.min(err.len())]).into_owned()) }
    }

    fn status(now: f64) -> String {
        let need = unsafe { cxrs_sky_status(now, core::ptr::null_mut(), 0) };
        let mut buf = vec![0u8; need];
        let wrote = unsafe { cxrs_sky_status(now, buf.as_mut_ptr(), buf.len()) };
        assert_eq!(wrote, need);
        String::from_utf8(buf).unwrap()
    }

    /// The owner is the process's one: every test that drives it takes the same lock.
    #[test]
    fn the_sky_owner_round_trips_through_the_c_abi() {
        let _lock = SKY_TEST_LOCK.lock();
        cxrs_sky_clear();
        let floats = cxrs_sky_block_floats() as usize;
        assert_eq!(floats, SKY_FLOATS);
        assert_eq!(cxrs_sky_driver_on(), 0);

        assert_eq!(apply("sky.driver", "server", 0.0), Ok(()));
        assert_eq!(cxrs_sky_driver_on(), 1);
        assert_eq!(apply("sky.sun", r#"{"dir":[2,0,0]}"#, 0.0), Ok(()));
        let err = apply("sky.sun", r#"{"dir":[0,0,0]}"#, 0.0).unwrap_err();
        assert!(err.contains("no direction"), "{err}");

        // a refusal longer than the buffer still reports its whole length
        let key = "sky.sun";
        let val = r#"{"dir":[0,0,0]}"#;
        let mut tiny = [0u8; 4];
        let n = unsafe { cxrs_sky_apply(key.as_ptr(), key.len(), val.as_ptr(), val.len(), 0.0, tiny.as_mut_ptr(), 4) };
        assert_eq!(n, err.len());
        assert_eq!(&tiny, &err.as_bytes()[..4]);
        let bad = [0xffu8, 0xfe];
        let n = unsafe { cxrs_sky_apply(bad.as_ptr(), 2, val.as_ptr(), val.len(), 0.0, core::ptr::null_mut(), 0) };
        assert!(n > 0, "not UTF-8 is refused");

        let mut block = vec![f32::NAN; floats];
        assert_eq!(unsafe { cxrs_sky_pack(0.0, block.as_mut_ptr(), block.len()) }, 1);
        let sun = cx_core::alloy::sky::off::SKY_SUN_DIR;
        assert_eq!(&block[sun..sun + 3], &[1.0, 0.0, 0.0]);
        assert!(block.iter().all(|v| v.is_finite()));
        assert_eq!(unsafe { cxrs_sky_pack(0.0, block.as_mut_ptr(), floats - 1) }, 0);
        assert_eq!(unsafe { cxrs_sky_pack(0.0, core::ptr::null_mut(), floats) }, 0);

        assert!(status(0.0).starts_with("driver server;"), "{}", status(0.0));
        let prefix = "SKY.SUN";
        unsafe { cxrs_sky_release(prefix.as_ptr(), prefix.len()) };
        assert_eq!(cxrs_sky_driver_on(), 1);
        assert!(status(0.0).contains("sun default"));

        // the switch and the latch, then a local line over the server's
        cxrs_sky_set_mode(0);
        assert_eq!(cxrs_sky_engine_on(), 1, "auto, and the server drives");
        cxrs_sky_set_failed(1);
        assert_eq!((cxrs_sky_engine_on(), cxrs_sky_failed()), (0, 1));
        cxrs_sky_set_failed(0);
        assert_eq!(cxrs_sky_engine_on(), 1);
        cxrs_sky_set_mode(2);
        assert_eq!(cxrs_sky_engine_on(), 0);
        cxrs_sky_set_mode(0);
        let (k, v) = ("sky.sun", r#"{"dir":[-1,0,0]}"#);
        let mut err = [0u8; 64];
        assert_eq!(unsafe { cxrs_sky_local(k.as_ptr(), k.len(), v.as_ptr(), v.len(), 0.0, err.as_mut_ptr(), 64) }, 0);
        assert!(status(0.0).ends_with("local: sky.sun"), "{}", status(0.0));
        // a chat form merges into the local scene line
        for v in [r#"{"sun":[180,30]}"#, r#"{"cover":0.5}"#] {
            assert_eq!(unsafe { cxrs_sky_local_scene(v.as_ptr(), v.len(), 0.0, err.as_mut_ptr(), 64) }, 0);
        }
        assert!(status(0.0).contains("scene sun 180/30 cover 0.50;"), "{}", status(0.0));
        let v = r#"{"sun":[0,91]}"#;
        let n = unsafe { cxrs_sky_local_scene(v.as_ptr(), v.len(), 0.0, err.as_mut_ptr(), 64) };
        assert!(String::from_utf8_lossy(&err[..n.min(64)]).contains("outside -90..90"));
        assert!(status(0.0).ends_with("local: sky.sun sky.scene"), "{}", status(0.0));

        cxrs_sky_clear();
        assert_eq!(cxrs_sky_driver_on(), 0);
        assert_eq!(cxrs_sky_engine_on(), 0);
        assert!(status(0.0).starts_with("driver none;"));
        assert!(status(0.0).contains("sun set"), "the player's line outlives a policy clear");
        cxrs_sky_local_clear();
        assert!(status(0.0).contains("sun default") && status(0.0).ends_with("local: none"));

        // the looks: CX's listed, and drawn by sky.look
        let text = |f: unsafe extern "C" fn(*mut u8, usize) -> usize| {
            let need = unsafe { f(core::ptr::null_mut(), 0) };
            let mut buf = vec![0u8; need];
            assert_eq!(unsafe { f(buf.as_mut_ptr(), buf.len()) }, need);
            String::from_utf8(buf).unwrap()
        };
        let list = text(cxrs_sky_looks);
        assert!(list.starts_with("default: "), "{list}");
        let shipped = cx_core::alloy::sky::LookSet::shipped();
        assert_eq!(list.lines().count(), shipped.looks().len());
        // the file's looks and `default`; Miri reads a one-row stand-in
        let held = if cfg!(miri) { 2 } else { 10 };
        assert!(text(cxrs_sky_looks_report).starts_with(&format!("{held} look(s) from CX's cx_skylooks.2da, 0 refused")));
        let (k, v) = ("sky.look", "default");
        assert_eq!(unsafe { cxrs_sky_local(k.as_ptr(), k.len(), v.as_ptr(), v.len(), 0.0, err.as_mut_ptr(), 64) }, 0);
        assert!(status(0.0).contains(&format!("drawn look default (built-in); looks {held} look(s)")), "{}", status(0.0));
        // a module's file replaces CX's whole: one look, one refused row, and the refusal is the caller's to log
        let file = b"2DA V2.0\n\n   Label Description STARS\n0  storm \"A storm.\" 0\n1  Bad \"Bad id.\" 0\n";
        unsafe { cxrs_sky_load_looks(file.as_ptr(), file.len(), 1) };
        assert_eq!(text(cxrs_sky_looks).lines().count(), 2);
        let report = text(cxrs_sky_looks_report);
        assert!(report.starts_with("2 look(s) from the module's cx_skylooks.2da, 1 refused\n"), "{report}");
        assert!(report.contains("row 1 (Bad)"), "{report}");
        // an unreadable file leaves only default; none found brings CX's back
        unsafe { cxrs_sky_load_looks(core::ptr::null(), 0, 1) };
        assert_eq!(text(cxrs_sky_looks).lines().count(), 1);
        unsafe { cxrs_sky_load_looks(core::ptr::null(), 0, 0) };
        assert_eq!(text(cxrs_sky_looks).lines().count(), shipped.looks().len());
        cxrs_sky_local_clear();
    }
}
/// The storm system's frame with the sky (`lightning::storm_tick`). Writes nothing when either pointer is null or
/// misaligned.
///
/// # Safety
/// `inp` must be valid for a read and `out` for a write of their structs for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_storm_tick(inp: *const StormIn, out: *mut StormOut) {
    if inp.is_null() || out.is_null() || !inp.is_aligned() || !out.is_aligned() {
        return;
    }
    let inp = unsafe { *inp };
    let mut o = StormOut::default();
    sky_storm_tick(&inp, &mut o);
    unsafe { *out = o };
}

/// Where a strike goes in the drawn sky at `now_sec`, near `azimuth` degrees from the eye at (`eye_x_km`,
/// `eye_y_km`); `bolt` 1 for a bolt. Writes nothing when `out` is null or misaligned.
///
/// # Safety
/// `out` must be valid for a write of a `Placement` for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_strike_place(now_sec: f64, eye_x_km: f32, eye_y_km: f32, azimuth: f32, seed: u32, bolt: u8, out: *mut Placement) {
    if out.is_null() || !out.is_aligned() {
        return;
    }
    let p = sky_strike_place(now_sec, [eye_x_km, eye_y_km], azimuth, seed, bolt != 0);
    unsafe { *out = p };
}

/// The storm system's live strike at `now_sec`. Nothing for a null or misaligned `f`.
///
/// # Safety
/// `f` must be valid for a read of a `StrikeFeed` for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sky_strike_feed(f: *const StrikeFeed, now_sec: f64) {
    if f.is_null() || !f.is_aligned() {
        return;
    }
    let f = unsafe { *f };
    sky_strike_feed(&f, now_sec);
}
