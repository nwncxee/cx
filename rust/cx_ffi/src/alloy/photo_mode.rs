//! C ABI for photo mode's Sky tab (`cx_core::alloy::sky::photo`, owned beside the sky session in
//! `rust/cx_host/src/services/alloy/sky_engine.rs`): the generated row table the panel draws from, the values it
//! shows, and the edits it makes. Every edit reaches the engine through the session's local lines on
//! `cxrs_photo_flush`.

use cx_core::alloy::sky::photo::{SCENE_RANGE, SCENE_SLOTS, TAPERED, UI, group_title, moon_hint_text};
use cx_core::alloy::sky::{FIELDS, SKY_FLOATS};
use cx_host::services::alloy::sky_engine::{
    photo_active, photo_base, photo_hold, photo_enter, photo_error, photo_event, photo_export, photo_flush, photo_leave,
    photo_look, photo_look_count, photo_moon, photo_moon_hint, photo_place, photo_reset, photo_reset_all,
    photo_reset_scene, photo_scene_view, photo_set, photo_set_base, photo_set_moon, photo_set_place, photo_set_scene,
    photo_set_sky, photo_set_tears, photo_shuffle_tears, photo_sky, photo_tears, photo_touched_count, photo_view,
};

use super::sky_engine::write_out;
use crate::{bytes_from_raw, bytes_from_raw_mut, ranges_disjoint};

/// One row of the Sky tab's table, as C# reads it.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct PhotoUiRow {
    /// The field's index in the schema (`cxrs_photo_set`'s `field`).
    pub field: u32,
    /// Its first float in the block (`cxrs_photo_view`'s `vals`).
    pub offset: u32,
    pub width: u32,
    /// The section: a stable number per group, the title from `cxrs_photo_ui_text`.
    pub group: u32,
    /// 0 amount, 1 number, 2 colour, 3 vector, 4 array.
    pub kind: u32,
    pub lo: f32,
    pub hi: f32,
    /// 1: the value grows with the square of the grip's position (`cxrs_kp_slider_snap_f32`'s `tapered`).
    pub tapered: u32,
}

/// Photo mode came up: the Sky tab's kept edits go back in on the next flush.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_enter() {
    photo_enter();
}

/// Photo mode went: every line the Sky tab holds is dropped now; the edits are kept for the session.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_leave(now_sec: f64) {
    photo_leave(now_sec);
}

/// Bring the session's local lines to what the Sky tab says; cheap when nothing changed. 1 when a line moved.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_flush(now_sec: f64) -> u8 {
    photo_flush(now_sec) as u8
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_active() -> u8 {
    photo_active() as u8
}

/// The "CX sky" switch: 1 on, 0 off (everything the tab draws released, the edits kept).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_set_sky(on: u8) {
    photo_set_sky(on != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_sky() -> u8 {
    photo_sky() as u8
}

/// Draw over the look named by the UTF-8 `id` (empty: the server's sky). 1 when taken, 0 for a look the loaded file
/// lacks or text that is not UTF-8.
///
/// # Safety
/// `ptr` must be valid for reads of `len` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_set_base(ptr: *const u8, len: usize) -> u8 {
    match core::str::from_utf8(unsafe { bytes_from_raw(ptr, len) }) {
        Ok(id) => photo_set_base(id) as u8,
        Err(_) => 0,
    }
}

/// The look the edits lie over (empty: the server's sky): its length, with as much as fits written to `buf`.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_base(buf: *mut u8, cap: usize) -> usize {
    unsafe { write_out(photo_base().as_bytes(), buf, cap) }
}

/// Every shown value into `vals` (block-shaped, `cxrs_sky_block_floats` long) and, per schema field, 1 into
/// `touched` where the player moved it. Writes as much as fits; allocates nothing. 0 when the two overlap.
///
/// # Safety
/// `vals` must be valid for writes of `vals_len` floats and `touched` of `touched_len` bytes, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_view(vals: *mut f32, vals_len: usize, touched: *mut u8, touched_len: usize) -> u8 {
    if !ranges_disjoint(vals, vals_len, touched, touched_len) || (!vals.is_null() && !vals.is_aligned()) {
        return 0;
    }
    let vals: &mut [f32] = if vals.is_null() || vals_len == 0 {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(vals, vals_len) }
    };
    let touched = unsafe { bytes_from_raw_mut(touched, touched_len) };
    photo_view(vals, touched);
    1
}

/// Move component `comp` of schema field `field` to `v`, clamped to its range. 1 when taken; 0 for a state field,
/// a component past its width or a value that is not finite.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_set(field: u32, comp: u32, v: f32) -> u8 {
    photo_set(field as usize, comp as usize, v) as u8
}

/// The field follows the base again.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_reset(field: u32) {
    photo_reset(field as usize);
}

/// "Reset all": every field and the scene follow the base again.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_reset_all() {
    photo_reset_all();
}

/// The scene slots' values into `vals` (the player's where moved, else the value in force) and, per slot, 1 into
/// `touched` where the player moved it; as much as fits.
///
/// # Safety
/// `vals` must be valid for writes of `len` floats and `touched` of `len` bytes, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_scene_view(vals: *mut f32, touched: *mut u8, len: usize) -> u8 {
    if vals.is_null() || touched.is_null() || !vals.is_aligned() || !ranges_disjoint(vals, len, touched, len) {
        return 0;
    }
    let n = len.min(SCENE_SLOTS);
    let vals = unsafe { core::slice::from_raw_parts_mut(vals, n) };
    let touched = unsafe { core::slice::from_raw_parts_mut(touched, n) };
    photo_scene_view(vals, touched);
    1
}

/// Scene slot `slot`'s range and its value when nothing is in force, into `out[0..3]`; 0 past the slots.
///
/// # Safety
/// `out` must be valid for writes of 3 floats for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_scene_range(slot: u32, out: *mut f32) -> u8 {
    let Some(&(lo, hi, def)) = SCENE_RANGE.get(slot as usize) else { return 0 };
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { core::slice::from_raw_parts_mut(out, 3) }.copy_from_slice(&[lo, hi, def]);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_set_scene(slot: u32, v: f32) -> u8 {
    photo_set_scene(slot as usize, v) as u8
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_reset_scene(slot: u32) {
    photo_reset_scene(slot as usize);
}

/// 1: the sun, moon and stars are placed by hand; 0: by the hour.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_set_place(place: u8) {
    photo_set_place(place != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_place() -> u8 {
    photo_place() as u8
}

/// 0 a flash, 1 a comet. 1 when taken; 0 while the switch is off or for another kind.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_event(kind: u8) -> u8 {
    photo_event(kind) as u8
}

/// 1 while photo mode's Hold freezes the storm's strike.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_hold() -> u8 {
    photo_hold() as u8
}

/// 1 when Selune draws by what the tab says (the Moon switch, else a phase in force, and a moon disc).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_moon() -> u8 {
    photo_moon() as u8
}

/// The Moon switch: 1 on (her phase held, a look without a disc given one), 0 off (no moon, no Tears).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_set_moon(on: u8) {
    photo_set_moon(on != 0);
}

/// 1 when the Tears draw by what the tab says.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_tears() -> u8 {
    photo_tears() as u8
}

/// The Tears switch: 1 on (a look without Tears given them), 0 off; the scatter is kept.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_set_tears(on: u8) {
    photo_set_tears(on != 0);
}

/// "Shuffle": the Tears on, scattered anew.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_shuffle_tears() {
    photo_shuffle_tears();
}

/// Why Selune, switched on, does not show at the last flush: a code, 0 when she shows or is off
/// (`cxrs_photo_moon_hint_text` gives its line).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_moon_hint() -> u8 {
    photo_moon_hint()
}

/// Hint `code`'s line for the panel (empty for 0 or an unknown code): its length, with as much as fits written to
/// `buf`.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_moon_hint_text(code: u8, buf: *mut u8, cap: usize) -> usize {
    unsafe { write_out(moon_hint_text(code).as_bytes(), buf, cap) }
}

/// How many fields the player moved.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_touched_count() -> u32 {
    photo_touched_count() as u32
}

/// The last refusal a flush met (empty when none): its length, with as much as fits written to `buf`.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_error(buf: *mut u8, cap: usize) -> usize {
    unsafe { write_out(photo_error().as_bytes(), buf, cap) }
}

/// "Copy as 2DA row": a header line naming the changed columns, then one row. Its length, with as much as fits
/// written to `buf`.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_export(buf: *mut u8, cap: usize) -> usize {
    unsafe { write_out(photo_export().as_bytes(), buf, cap) }
}

/// How many looks the loaded file gave (`default` first).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_look_count() -> u32 {
    photo_look_count() as u32
}

/// Look `i`'s id (`which` 0) or description (1): its length, with as much as fits written to `buf`; 0 past the end.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_look_text(i: u32, which: u8, buf: *mut u8, cap: usize) -> usize {
    let Some((id, desc)) = photo_look(i as usize) else { return 0 };
    let text = if which == 0 { id } else { desc };
    unsafe { write_out(text.as_bytes(), buf, cap) }
}

/// The schema's field count (`cxrs_photo_view`'s `touched` length).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_field_count() -> u32 {
    FIELDS.len() as u32
}

/// The Sky tab's row count: every field a look sets, once, in drawing order.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_photo_ui_count() -> u32 {
    UI.len() as u32
}

/// Row `i` of the Sky tab into `out`; 0 past the end.
///
/// # Safety
/// `out` must be valid for writes of one `PhotoUiRow` for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_ui_row(i: u32, out: *mut PhotoUiRow) -> u8 {
    let Some(row) = UI.get(i as usize) else { return 0 };
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let f = &FIELDS[row.field];
    let (lo, hi) = f.range.unwrap_or((0.0, 1.0));
    debug_assert!(f.offset + f.width <= SKY_FLOATS);
    unsafe {
        out.write(PhotoUiRow {
            field: row.field as u32,
            offset: f.offset as u32,
            width: f.width as u32,
            group: row.group as u32,
            kind: row.kind as u32,
            lo,
            hi,
            tapered: TAPERED.contains(&row.field) as u32,
        })
    };
    1
}

/// Row `i`'s field name (`which` 0), its description (1) or its section's title (2): the length, with as much as
/// fits written to `buf`; 0 past the end.
///
/// # Safety
/// `buf` (when not null) must be valid for writes of `cap` bytes for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_photo_ui_text(i: u32, which: u8, buf: *mut u8, cap: usize) -> usize {
    let Some(row) = UI.get(i as usize) else { return 0 };
    let text = match which {
        0 => row.name,
        1 => row.desc,
        _ => group_title(row.group),
    };
    unsafe { write_out(text.as_bytes(), buf, cap) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(f: impl Fn(*mut u8, usize) -> usize) -> String {
        let need = f(core::ptr::null_mut(), 0);
        let mut buf = vec![0u8; need];
        assert_eq!(f(buf.as_mut_ptr(), buf.len()), need);
        String::from_utf8(buf).unwrap()
    }

    #[test]
    fn the_table_reads_through_the_c_abi() {
        let n = cxrs_photo_ui_count();
        assert!(n > 0);
        let mut row = PhotoUiRow::default();
        assert_eq!(unsafe { cxrs_photo_ui_row(0, &mut row) }, 1);
        assert!(row.lo <= row.hi);
        assert!((0..n).any(|i| unsafe { cxrs_photo_ui_row(i, &mut row) } == 1 && row.kind == 0), "the amounts are rows");
        assert_eq!(unsafe { cxrs_photo_ui_row(n, &mut row) }, 0);
        let name = text(|b, c| unsafe { cxrs_photo_ui_text(0, 0, b, c) });
        assert_eq!(name, FIELDS[row_field(0)].name);
        assert!(!text(|b, c| unsafe { cxrs_photo_ui_text(0, 2, b, c) }).is_empty());
        assert_eq!(unsafe { cxrs_photo_ui_text(n, 0, core::ptr::null_mut(), 0) }, 0);
        let mut range = [0f32; 3];
        assert_eq!(unsafe { cxrs_photo_scene_range(0, range.as_mut_ptr()) }, 1);
        assert_eq!(range, [0.0, 24.0, 12.0]);
        assert_eq!(unsafe { cxrs_photo_scene_range(SCENE_SLOTS as u32, range.as_mut_ptr()) }, 0);
    }

    /// Haze hides the sky's low end within the first fifth of its range, the painted horizon's mixes in evenly.
    #[test]
    fn the_haze_that_saturates_has_a_tapered_slider() {
        let mut row = PhotoUiRow::default();
        let mut tapered = |name: &str| {
            let i = UI.iter().position(|r| r.name == name).unwrap();
            assert_eq!(unsafe { cxrs_photo_ui_row(i as u32, &mut row) }, 1);
            assert_eq!((row.lo, row.hi), FIELDS[row.field as usize].range.unwrap());
            row.tapered == 1
        };
        assert!(tapered("SKY_HAZE_WEATHER") && tapered("SKY_MIE_SCAT") && tapered("SKY_MIE_EXT"));
        assert!(!tapered("HORIZON_HAZE") && !tapered("SKY_MIE_G"));
    }

    fn row_field(i: u32) -> usize {
        let mut row = PhotoUiRow::default();
        unsafe { cxrs_photo_ui_row(i, &mut row) };
        row.field as usize
    }

    /// The owner is the process's one: this test and the sky owner's own take the same lock.
    #[test]
    fn an_edit_reads_back_and_leaving_releases_it() {
        let _lock = super::super::sky_engine::SKY_TEST_LOCK.lock();
        let mut row = PhotoUiRow::default();
        // the first number row with a range wider than a point
        let i = (0..cxrs_photo_ui_count())
            .find(|&i| unsafe { cxrs_photo_ui_row(i, &mut row) } == 1 && row.kind == 1 && row.hi > row.lo)
            .unwrap();
        unsafe { cxrs_photo_ui_row(i, &mut row) };
        cxrs_photo_enter();
        cxrs_photo_set_sky(1);
        assert_eq!(cxrs_photo_active(), 1);
        assert_eq!(cxrs_photo_set(row.field, 0, row.hi + 1000.0), 1);
        cxrs_photo_flush(0.0);
        let floats = SKY_FLOATS;
        let mut vals = vec![0f32; floats];
        let mut touched = vec![0u8; FIELDS.len()];
        assert_eq!(unsafe { cxrs_photo_view(vals.as_mut_ptr(), vals.len(), touched.as_mut_ptr(), touched.len()) }, 1);
        assert_eq!(vals[row.offset as usize], row.hi, "clamped to the range");
        assert_eq!(touched[row.field as usize], 1);
        assert_eq!(cxrs_photo_touched_count(), 1);
        let err = text(|b, c| unsafe { cxrs_photo_error(b, c) });
        assert!(err.is_empty(), "{err}");
        assert_eq!(cxrs_photo_sky(), 1);
        let row_text = text(|b, c| unsafe { cxrs_photo_export(b, c) });
        let name = FIELDS[row.field as usize].name;
        assert!(row_text.starts_with("Label Description") && row_text.contains(name), "{row_text}");
        // a look by id, then an unknown one refused
        let id = text(|b, c| unsafe { cxrs_photo_look_text(0, 0, b, c) });
        assert_eq!(id, "default");
        assert_eq!(unsafe { cxrs_photo_set_base(id.as_ptr(), id.len()) }, 1);
        assert_eq!(text(|b, c| unsafe { cxrs_photo_base(b, c) }), "default");
        let bad = "no-such-look";
        assert_eq!(unsafe { cxrs_photo_set_base(bad.as_ptr(), bad.len()) }, 0);
        assert_eq!(unsafe { cxrs_photo_look_text(cxrs_photo_look_count(), 0, core::ptr::null_mut(), 0) }, 0);
        assert_eq!(unsafe { cxrs_photo_set_base(core::ptr::null(), 0) }, 1);
        // the scene, an event, then leaving
        assert_eq!(cxrs_photo_set_scene(0, 30.0), 1);
        let (mut sv, mut st) = ([0f32; SCENE_SLOTS], [0u8; SCENE_SLOTS]);
        assert_eq!(unsafe { cxrs_photo_scene_view(sv.as_mut_ptr(), st.as_mut_ptr(), SCENE_SLOTS) }, 1);
        assert_eq!((sv[0], st[0]), (24.0, 1));
        assert_eq!(cxrs_photo_event(0), 1);
        assert_eq!(cxrs_photo_event(9), 0, "an unknown kind is no event");
        // Selune and her Tears by default; off and on again, and a new scatter
        cxrs_photo_flush(0.0);
        assert_eq!((cxrs_photo_moon(), cxrs_photo_tears()), (1, 1));
        cxrs_photo_set_moon(0);
        cxrs_photo_set_tears(0);
        cxrs_photo_flush(0.0);
        assert_eq!((cxrs_photo_moon(), cxrs_photo_tears()), (0, 0));
        assert_eq!(cxrs_photo_moon_hint(), 0, "no hint for a moon switched off");
        cxrs_photo_set_moon(1);
        cxrs_photo_shuffle_tears();
        cxrs_photo_flush(0.0);
        assert_eq!((cxrs_photo_moon(), cxrs_photo_tears()), (1, 1));
        // the hour held at 24, the built-in moon is high in the night: she shows, so no hint
        assert_eq!(cxrs_photo_moon_hint(), 0);
        assert!(text(|b, c| unsafe { cxrs_photo_moon_hint_text(2, b, c) }).contains("below the horizon"));
        assert!(text(|b, c| unsafe { cxrs_photo_moon_hint_text(0, b, c) }).is_empty());
        cxrs_photo_leave(0.0);
        assert_eq!(cxrs_photo_active(), 0);
        cxrs_photo_reset_all();
        cxrs_photo_reset(row.field);
        cxrs_photo_reset_scene(0);
        cxrs_photo_set_sky(0);
        cxrs_photo_set_place(0);
        assert_eq!(cxrs_photo_place(), 0);
        assert_eq!(cxrs_photo_tears(), 1, "reset, the Tears follow the defaults: on");
        assert_eq!(cxrs_photo_field_count() as usize, FIELDS.len());
        let mut status = [0u8; 512];
        let n = unsafe { super::super::sky_engine::cxrs_sky_status(0.0, status.as_mut_ptr(), status.len()) };
        let status = core::str::from_utf8(&status[..n.min(512)]).unwrap();
        assert!(status.ends_with("local: none"), "leaving dropped every line: {status}");
    }
}