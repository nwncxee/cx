//! C ABI for photo mode's Color tab (`rust/cx_host/src/services/alloy/color_look.rs`, over
//! `cx_core::alloy::pass::grade`): the table of sliders the panel draws from, the look's numbers and curves, its files, and
//! the bake that puts it on screen as `cx_alloy::lut`'s edited cube.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::lut::{EDIT, LUT};
use cx_core::alloy::pass::grade::{BAND_DEGREES, BAND_NAMES, CURVE_NAMES, G_TONES, GROUP_TITLES, PARAMS, PRESETS, TONE_NAMES, wheel};
use cx_host::services::alloy::color_look::{self as look, Load};

use super::sky_engine::write_out;
use crate::{bytes_from_raw, ranges_disjoint};

/// One slider of the Color tab, as C# reads it (20 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct ColorRow {
    /// The section, and which tone or colour of it (`grade::G_*`, `grade::TONE_NAMES`, `grade::BAND_NAMES`).
    pub group: u32,
    pub sub: u32,
    pub lo: f32,
    pub hi: f32,
    /// The neutral value.
    pub def: f32,
}

/// `cxrs_color_text`'s tables.
pub const TEXT_LABEL: u8 = 0;
pub const TEXT_TIP: u8 = 1;
pub const TEXT_GROUP: u8 = 2;
pub const TEXT_TONE: u8 = 3;
pub const TEXT_BAND: u8 = 4;
pub const TEXT_PRESET: u8 = 5;
pub const TEXT_PRESET_TIP: u8 = 6;
pub const TEXT_CURVE: u8 = 7;
/// The live ones: what the last command said, the starting LUT, the one a load wants, the saved look this is.
pub const TEXT_SAID: u8 = 8;
pub const TEXT_START: u8 = 9;
pub const TEXT_WANTED: u8 = 10;
pub const TEXT_OPEN: u8 = 11;
/// File `i`'s name.
pub const TEXT_FILE: u8 = 12;

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_count() -> u32 {
    PARAMS.len() as u32
}

/// Slider `i`; 0 past the end.
///
/// # Safety
/// `out` (when not null) must be writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_color_row(i: u32, out: *mut ColorRow) -> u8 {
    let Some(p) = PARAMS.get(i as usize).filter(|_| !out.is_null() && out.is_aligned()) else { return 0 };
    unsafe { out.write(ColorRow { group: p.group.into(), sub: p.sub.into(), lo: p.lo, hi: p.hi, def: p.def }) };
    1
}

/// Text `i` of table `which`: its length, with as much as fits written to `buf`; 0 past the end.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_color_text(which: u8, i: u32, buf: *mut u8, cap: usize) -> usize {
    let i = i as usize;
    let of = |t: &[&'static str]| t.get(i).copied().unwrap_or("");
    let live;
    let text = match which {
        TEXT_LABEL => PARAMS.get(i).map_or("", |p| p.label),
        TEXT_TIP => PARAMS.get(i).map_or("", |p| p.tip),
        TEXT_GROUP => of(&GROUP_TITLES),
        TEXT_TONE => of(&TONE_NAMES),
        TEXT_BAND => of(&BAND_NAMES),
        TEXT_PRESET => PRESETS.get(i).map_or("", |p| p.name),
        TEXT_PRESET_TIP => PRESETS.get(i).map_or("", |p| p.tip),
        TEXT_CURVE => of(&CURVE_NAMES),
        _ => {
            live = match which {
                TEXT_SAID => look::said(),
                TEXT_START => look::start_name(),
                TEXT_WANTED => look::wanted(),
                TEXT_OPEN => look::open_name(),
                TEXT_FILE => look::found(i).map(|f| f.name).unwrap_or_default(),
                _ => return 0,
            };
            &live
        }
    };
    unsafe { write_out(text.as_bytes(), buf, cap) }
}

/// The swatch beside slider `i`'s section: the tone's hue as it is set, or the colour the sliders move; packed RGB.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_swatch(group: u32, sub: u32, hue: f32) -> u32 {
    let deg = if group == u32::from(G_TONES) { hue } else { BAND_DEGREES.get(sub as usize).copied().unwrap_or(0.0) };
    let deg = if deg.is_finite() { deg } else { 0.0 };
    wheel(deg).iter().fold(0, |rgb, c| rgb << 8 | (c * 255.0 + 0.5) as u32)
}

/// Every number of the look into `vals`, as many as fit; allocates nothing.
///
/// # Safety
/// `vals` (when not null) must be aligned and valid for writes of `len` floats for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_color_view(vals: *mut f32, len: usize) {
    if let Some(v) = unsafe { floats(vals, len) } {
        look::view(v);
    }
}

/// # Safety
/// `p` (when not null) must be valid for writes of `len` floats for `'a`.
unsafe fn floats<'a>(p: *mut f32, len: usize) -> Option<&'a mut [f32]> {
    (!p.is_null() && p.is_aligned() && len <= isize::MAX as usize / 4)
        .then(|| unsafe { core::slice::from_raw_parts_mut(p, len) })
}

/// Slider `i` to `v`, held to its range. 1 when taken.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_set(i: u32, v: f32) -> u8 {
    look::set(i as usize, v).into()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_reset(i: u32) {
    look::reset(i as usize);
}

/// The mouse button went up: the next change is one of its own to undo.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_settle() {
    look::settle();
}

/// `cxrs_color_do`'s commands.
pub const DO_UNDO: u8 = 0;
pub const DO_START_OVER: u8 = 1;
pub const DO_DROP_START: u8 = 2;
/// Preset `arg`.
pub const DO_PRESET: u8 = 3;
/// Curve `arg` straight.
pub const DO_CURVE_RESET: u8 = 4;

/// The game draws no LUT: a neutral look that is not the player's yet.
pub const DO_FOLLOW_NONE: u8 = 5;

/// One press. 1 when it did something.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_do(cmd: u8, arg: u32) -> u8 {
    match cmd {
        DO_UNDO => return look::undo().into(),
        DO_START_OVER => look::start_over(),
        DO_DROP_START => look::drop_start(),
        DO_PRESET => return look::preset(arg as usize).into(),
        DO_CURVE_RESET => look::curve_reset(arg as usize),
        DO_FOLLOW_NONE => look::follow_none(),
        _ => return 0,
    }
    1
}

/// `cxrs_color_state`'s bits.
pub const STATE_OWNED: u32 = 1;
pub const STATE_CAN_UNDO: u32 = 2;
pub const STATE_UNFILED: u32 = 4;
/// Curve `c` is moved: this shifted left by `c`.
pub const STATE_CURVE: u32 = 16;

/// What the look stands at, as bits: the player's own, something to undo, changes in no file, and each curve moved.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_state() -> u32 {
    let bit = |on: bool, b: u32| if on { b } else { 0 };
    let curves = (0..CURVE_NAMES.len()).fold(0, |s, c| s | bit(look::curve_moved(c), STATE_CURVE << c));
    curves | bit(look::owned(), STATE_OWNED) | bit(look::can_undo(), STATE_CAN_UNDO) | bit(look::unfiled(), STATE_UNFILED)
}

/// Curve `c`'s points into `points` (x then y) and its line at even steps into `line`, as much as fits: how many points
/// it has, 0 for no such curve or buffers that overlap. Allocates nothing.
///
/// # Safety
/// `points` and `line` must be aligned and valid for writes of their lengths in floats for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_color_curve(c: u32, points: *mut f32, points_len: usize, line: *mut f32, line_len: usize) -> u32 {
    if !ranges_disjoint(points, points_len, line, line_len) {
        return 0;
    }
    let (Some(p), Some(l)) = (unsafe { floats(points, points_len) }, unsafe { floats(line, line_len) }) else { return 0 };
    look::curve_view(c as usize, p, l) as u32
}

/// A new point on curve `c`: its index, or -1 when it cannot be there.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_curve_add(c: u32, x: f32, y: f32) -> i32 {
    look::curve_add(c as usize, x, y).map_or(-1, |i| i as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_curve_move(c: u32, i: u32, x: f32, y: f32) -> u8 {
    look::curve_move(c as usize, i as usize, x, y).into()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_curve_remove(c: u32, i: u32) -> u8 {
    look::curve_remove(c as usize, i as usize).into()
}

/// The LUTs in the folder at the UTF-8 path `ptr`, read again: how many. 0 for a path that is not UTF-8.
///
/// # Safety
/// `ptr` must be valid for reads of `len` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_color_files(ptr: *const u8, len: usize) -> u32 {
    core::str::from_utf8(unsafe { bytes_from_raw(ptr, len) }).map_or(0, |dir| look::open_files(dir) as u32)
}

/// Whether file `i` was made here, and so may be deleted from here.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_file_ours(i: u32) -> u8 {
    look::found(i as usize).is_some_and(|f| f.ours).into()
}

/// Save (`cmd` 0) the look as `ptr`, or delete (1) the one called so: `color_look::DONE`, `REFUSED` or `ASKS`, with why in
/// [`TEXT_SAID`].
///
/// # Safety
/// `ptr` must be valid for reads of `len` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_color_file_do(cmd: u8, ptr: *const u8, len: usize, sure: u8) -> u8 {
    let Ok(name) = core::str::from_utf8(unsafe { bytes_from_raw(ptr, len) }) else { return look::REFUSED };
    match cmd {
        0 => look::save(name, sure != 0),
        1 => look::delete(name, sure != 0),
        _ => look::REFUSED,
    }
}

/// What to open (C# mirror `RustColorLoad`, 64 bytes on 64-bit): the name, the asset's bytes (null: the folder's file of
/// that name), and for a second try the starting LUT the first one wanted.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct ColorLoad {
    pub name: *const u8,
    pub name_len: usize,
    pub raw: *const u8,
    pub raw_len: usize,
    pub start: *const u8,
    pub start_len: usize,
    pub strength: f32,
    pub kind: u8,
    pub start_kind: u8,
    /// The shim looked for the starting LUT, whatever it found.
    pub looked: u8,
    pub sure: u8,
    /// Only following the LUT the game draws.
    pub follow: u8,
    pub _pad: [u8; 7],
}

/// Opens a LUT: a look with its sliders, any other as the starting point of a new one. `color_look::DONE`, `REFUSED`, `ASKS`,
/// `NOT_HERE` or `WANTS_START` ([`TEXT_WANTED`] names it: call again with `looked`).
///
/// # Safety
/// `q` must be readable and aligned, and each of its pointers null or valid for reads of its length, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_color_load(q: *const ColorLoad) -> u8 {
    if q.is_null() || !q.is_aligned() {
        return look::REFUSED;
    }
    let q = unsafe { q.read() };
    let Ok(name) = core::str::from_utf8(unsafe { bytes_from_raw(q.name, q.name_len) }) else { return look::REFUSED };
    let asset = |p: *const u8, n: usize, kind: u8| (!p.is_null()).then(|| (unsafe { bytes_from_raw(p, n) }, kind));
    look::load(&Load {
        name,
        raw: asset(q.raw, q.raw_len, q.kind),
        looked: q.looked != 0,
        start: asset(q.start, q.start_len, q.start_kind),
        strength: if q.strength.is_finite() { q.strength } else { 1.0 },
        sure: q.sure != 0,
        follow: q.follow != 0,
    })
}

/// `dir`'s `name.txt` when it is a 3D `.cube`, as it is on disk now: its length, with as much as fits written to `buf`; 0
/// for none.
///
/// # Safety
/// `dir` and `name` must be valid for reads of their lengths and `buf` (when not null) for writes of `cap` bytes, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_color_read_file(
    dir: *const u8,
    dir_len: usize,
    name: *const u8,
    name_len: usize,
    buf: *mut u8,
    cap: usize,
) -> usize {
    let text = |p, n| core::str::from_utf8(unsafe { bytes_from_raw(p, n) }).unwrap_or("");
    let raw = look::read_file(text(dir, dir_len), text(name, name_len)).unwrap_or_default();
    unsafe { write_out(&raw, buf, cap) }
}

/// Bakes the look when it changed since the last call, and answers what a LUT frame names it by
/// (`cx_alloy::lut::LutFrame::want`).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_bake() -> u32 {
    look::bake(|d, texels| LUT.lock().edit(d, texels));
    EDIT
}

/// The byte size of a mirrored struct, for the shim's mirror check: 0 `ColorRow`, 1 `ColorLoad`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_color_abi_size(which: u32) -> usize {
    match which {
        0 => size_of::<ColorRow>(),
        1 => size_of::<ColorLoad>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The look is one global: its tests take turns.
    static TEST_LOCK: cx_host::platform::sync::SpinMutex<()> = cx_host::platform::sync::SpinMutex::new(());

    fn text(which: u8, i: u32) -> String {
        let mut buf = [0u8; 256];
        let n = unsafe { cxrs_color_text(which, i, buf.as_mut_ptr(), buf.len()) };
        String::from_utf8_lossy(&buf[..n.min(256)]).into_owned()
    }

    #[test]
    fn the_table_reads_whole_and_stops_at_its_end() {
        let n = cxrs_color_count();
        let mut r = ColorRow::default();
        for i in 0..n {
            assert_eq!(unsafe { cxrs_color_row(i, &mut r) }, 1);
            assert!(r.lo < r.hi && !text(TEXT_LABEL, i).is_empty() && !text(TEXT_TIP, i).is_empty());
            assert!(!text(TEXT_GROUP, r.group).is_empty());
        }
        assert_eq!(unsafe { cxrs_color_row(n, &mut r) } + unsafe { cxrs_color_row(0, core::ptr::null_mut()) }, 0);
        for which in 0..=TEXT_FILE + 1 {
            assert_eq!(text(which, u32::MAX).is_empty(), !(TEXT_SAID..=TEXT_OPEN).contains(&which) || text(which, 0).is_empty());
        }
        assert_eq!((text(TEXT_BAND, 3), text(TEXT_TONE, 2), text(TEXT_CURVE, 0)), ("Green".into(), "Highlights".into(), "All".into()));
        // green's band is pure green, and a tone's swatch is the hue it is set to
        assert_eq!((cxrs_color_swatch(3, 3, 0.0), cxrs_color_swatch(2, 0, 240.0)), (0x00ff00, 0x0000ff));
        assert_eq!([0, 1, 2].map(|w| cxrs_color_abi_size(w)), [20, 64, 0]);
    }

    #[test]
    fn a_change_shows_and_is_undone_and_bad_pointers_are_refused() {
        let _t = TEST_LOCK.lock();
        look::reset_for_test();
        assert_eq!((cxrs_color_state(), cxrs_color_set(1, 30.0), cxrs_color_set(999, 1.0)), (0, 1, 0));
        let mut v = [0.0f32; 3];
        unsafe { cxrs_color_view(v.as_mut_ptr(), 3) };
        assert_eq!((v, cxrs_color_state()), ([0.0, 30.0, 0.0], STATE_OWNED | STATE_CAN_UNDO | STATE_UNFILED));
        assert_eq!((cxrs_color_do(DO_UNDO, 0), cxrs_color_do(DO_UNDO, 0), cxrs_color_state()), (1, 0, 0));

        assert_eq!((cxrs_color_curve_add(1, 0.5, 0.8), cxrs_color_curve_add(9, 0.5, 0.8)), (1, -1));
        let (mut p, mut l) = ([0.0f32; 16], [0.0f32; 3]);
        assert_eq!(unsafe { cxrs_color_curve(1, p.as_mut_ptr(), 16, l.as_mut_ptr(), 3) }, 3);
        assert_eq!((p[2], p[3], l), (0.5, 0.8, [0.0, 0.8, 1.0]));
        assert_eq!(cxrs_color_state() & (STATE_CURVE << 1 | STATE_CURVE), STATE_CURVE << 1);
        assert_eq!(unsafe { cxrs_color_curve(1, p.as_mut_ptr(), 16, p.as_mut_ptr(), 3) }, 0);
        assert_eq!((cxrs_color_curve_move(1, 1, 0.4, 0.6), cxrs_color_curve_remove(1, 0), cxrs_color_curve_remove(1, 1)), (1, 0, 1));
        assert_eq!((cxrs_color_do(DO_PRESET, 0), cxrs_color_do(DO_PRESET, 99), cxrs_color_do(DO_START_OVER, 0)), (1, 0, 1));
        assert_eq!(cxrs_color_do(77, 0), 0);

        unsafe { cxrs_color_view(core::ptr::null_mut(), 9) };
        assert_eq!(unsafe { cxrs_color_load(core::ptr::null()) }, look::REFUSED);
        assert_eq!(unsafe { cxrs_color_file_do(0, [0xffu8].as_ptr(), 1, 1) }, look::REFUSED);
        assert_eq!(unsafe { cxrs_color_file_do(9, b"x".as_ptr(), 1, 1) }, look::REFUSED);
        assert_eq!(unsafe { cxrs_color_read_file(core::ptr::null(), 0, b"x".as_ptr(), 1, core::ptr::null_mut(), 0) }, 0);
        look::reset_for_test();
    }

    #[test]
    fn a_lut_of_the_servers_opens_from_its_bytes_and_bakes() {
        let _t = TEST_LOCK.lock();
        look::reset_for_test();
        let raw = b"LUT_3D_SIZE 2\n0 0 0\n0 1 0\n0 0 1\n0 1 1\n1 0 0\n1 1 0\n1 0 1\n1 1 1\n";
        let none = core::ptr::null();
        let q = ColorLoad {
            name: b"lut_a".as_ptr(),
            name_len: 5,
            raw: raw.as_ptr(),
            raw_len: raw.len(),
            start: none,
            start_len: 0,
            strength: 1.0,
            kind: 0,
            start_kind: 0,
            looked: 0,
            sure: 0,
            follow: 1,
            _pad: [0; 7],
        };
        assert_eq!(unsafe { cxrs_color_load(&q) }, look::DONE, "{}", text(TEXT_SAID, 0));
        assert_eq!((text(TEXT_START, 0).as_str(), cxrs_color_state()), ("lut_a", 0));
        assert_eq!(cxrs_color_bake(), EDIT);
        assert!(!look::bake(|_, _| {}), "the bake took the change");
        assert_eq!(unsafe { cxrs_color_load(&ColorLoad { raw: none, ..q }) }, look::NOT_HERE);
        look::reset_for_test();
    }
}
