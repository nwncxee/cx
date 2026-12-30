use cx_core::services::autobuff::{
    BuffRun, BuffStep, buff_key_action, buff_run_start, buff_run_tick, decode_buff_seq,
    encode_buff_seq,
};
use cx_core::services::quickcast_island::{IslandIn, IslandPlace, IslandSize, island_corner, island_place, island_size};
use cx_core::services::spellbook::{
    DesiredSpell, LoadoutEntry, MemOp, MemSlot, QbSlotEntry, QuickcastChromeBands,
    RadialSlotEntry, ascii_contains_ci, classify_spell_for_target, decode_loadout,
    decode_qb_loadout, decode_radial, effective_spell_level, encode_loadout, encode_qb_loadout,
    encode_radial, is_valid_single_meta, meta_level_cost, pack_spell_id, plan_level_diff,
    quickcast_adjust_scroll_offset, quickcast_chrome_bands, quickcast_content_start_y,
    quickcast_hit_takes_pointer, quickcast_measure_content_height, quickcast_right_click_self,
    quickcast_visibility,
    quickcast_wheel_consumes, radial_cycle_page, radial_hit_test, radial_key_to_wedge,
    radial_wedge_center, unpack_spell_id,
};

use crate::{bytes_from_raw, bytes_from_raw_mut};

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: u32) -> &'a [T] {
    if len == 0 || ptr.is_null() {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(ptr, len as usize) }
    }
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: u32) -> &'a mut [T] {
    if len == 0 || ptr.is_null() {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(ptr, len as usize) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_pack_id(
    spell_id: u16,
    class_idx: u8,
    domain_level: u8,
    meta: u8,
    spontaneous: u8,
) -> u64 {
    pack_spell_id(spell_id, class_idx, domain_level, meta, spontaneous != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_unpack_id(
    packed: u64,
    out_spell_id: *mut u16,
    out_class_idx: *mut u8,
    out_domain_level: *mut u8,
    out_meta: *mut u8,
    out_spontaneous: *mut u8,
) {
    let u = unpack_spell_id(packed);
    if !out_spell_id.is_null() {
        unsafe { *out_spell_id = u.spell_id };
    }
    if !out_class_idx.is_null() {
        unsafe { *out_class_idx = u.class_idx };
    }
    if !out_domain_level.is_null() {
        unsafe { *out_domain_level = u.domain_level };
    }
    if !out_meta.is_null() {
        unsafe { *out_meta = u.meta };
    }
    if !out_spontaneous.is_null() {
        unsafe { *out_spontaneous = if u.spontaneous { 1 } else { 0 } };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_meta_cost(
    meta: u8,
    c_emp: i8,
    c_ext: i8,
    c_max: i8,
    c_qck: i8,
    c_sil: i8,
    c_stl: i8,
) -> i8 {
    meta_level_cost(meta, c_emp, c_ext, c_max, c_qck, c_sil, c_stl)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_meta_valid_single(meta: u8) -> u8 {
    if is_valid_single_meta(meta) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_effective_level(
    base_level: u8,
    meta: u8,
    owned_mask: u8,
    allowed_mask: u8,
    c_emp: i8,
    c_ext: i8,
    c_max: i8,
    c_qck: i8,
    c_sil: i8,
    c_stl: i8,
) -> u8 {
    effective_spell_level(
        base_level,
        meta,
        owned_mask,
        allowed_mask,
        c_emp,
        c_ext,
        c_max,
        c_qck,
        c_sil,
        c_stl,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_classify_target(
    target_kind: u8,
    spell_target_type: u16,
    hostile_setting: u8,
    out_relevance: *mut u8,
    out_dispatch: *mut u8,
) {
    let c = classify_spell_for_target(target_kind, spell_target_type, hostile_setting != 0);
    if !out_relevance.is_null() {
        unsafe { *out_relevance = c.relevance };
    }
    if !out_dispatch.is_null() {
        unsafe { *out_dispatch = c.dispatch };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_plan_level_diff(
    current: *const MemSlot,
    current_len: u32,
    desired: *const DesiredSpell,
    desired_len: u32,
    out_ops: *mut MemOp,
    out_cap: u32,
) -> u32 {
    let cur = unsafe { slice_from_raw(current, current_len) };
    let des = unsafe { slice_from_raw(desired, desired_len) };
    let out = unsafe { slice_from_raw_mut(out_ops, out_cap) };
    plan_level_diff(cur, des, out) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_radial_hit(
    dx: f32,
    dy: f32,
    inner_r: f32,
    outer_r: f32,
    wedge_count: u8,
) -> i32 {
    radial_hit_test(dx, dy, inner_r, outer_r, wedge_count)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_radial_cycle_page(
    current_page: u8,
    page_count: u8,
    delta: i32,
) -> u8 {
    radial_cycle_page(current_page, page_count, delta)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_radial_key_to_wedge(sdl_key: i32, wedge_count: u8) -> i32 {
    radial_key_to_wedge(sdl_key, wedge_count)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_radial_wedge_center(
    wedge_idx: u8,
    wedge_count: u8,
    radius: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let (x, y) = radial_wedge_center(wedge_idx, wedge_count, radius);
    if !out_x.is_null() {
        unsafe { *out_x = x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = y };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_ascii_contains_ci(
    haystack: *const u8,
    hay_len: u32,
    needle: *const u8,
    needle_len: u32,
) -> u8 {
    let h = unsafe { bytes_from_raw(haystack, hay_len as usize) };
    let n = unsafe { bytes_from_raw(needle, needle_len as usize) };
    if ascii_contains_ci(h, n) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_quickcast_visible(
    uses_left: u8,
    ready_only: u8,
    excluded: u8,
    show_excluded: u8,
    relevance: u8,
    context_mode: u8,
) -> u8 {
    quickcast_visibility(
        uses_left,
        ready_only != 0,
        excluded != 0,
        show_excluded != 0,
        relevance,
        context_mode,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spell_quickcast_hit_takes_pointer(
    in_window: u8,
    click_through: u8,
    locked: u8,
    on_spell: u8,
    on_meta_pill: u8,
    on_visible_scrollbar: u8,
    on_unlocked_chrome: u8,
) -> u8 {
    if quickcast_hit_takes_pointer(
        in_window != 0,
        click_through != 0,
        locked != 0,
        on_spell != 0,
        on_meta_pill != 0,
        on_visible_scrollbar != 0,
        on_unlocked_chrome != 0,
    ) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spell_quickcast_wheel_consumes(
    pointer_hits: u8,
    click_through: u8,
    overflows: u8,
) -> u8 {
    if quickcast_wheel_consumes(pointer_hits != 0, click_through != 0, overflows != 0) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_quickcast_chrome_bands(
    content_top: f32,
    content_bottom: f32,
    meta_h: f32,
    gap: f32,
    grow_from_bottom: u8,
    out_bands: *mut QuickcastChromeBands,
) {
    let b = quickcast_chrome_bands(content_top, content_bottom, meta_h, gap, grow_from_bottom != 0);
    if !out_bands.is_null() {
        unsafe { *out_bands = b };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_quickcast_measure_content_height(
    level_counts: *const u32,
    level_len: u32,
    compact: u8,
    avail_w: f32,
    scale: f32,
) -> f32 {
    let counts = unsafe { slice_from_raw(level_counts, level_len) };
    quickcast_measure_content_height(counts, compact != 0, avail_w, scale)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_quickcast_island_size(
    level_counts: *const u32,
    level_len: u32,
    input: *const IslandIn,
    out: *mut IslandSize,
) {
    let counts = unsafe { slice_from_raw(level_counts, level_len) };
    let size = unsafe { input.as_ref() }.map_or_else(IslandSize::default, |i| island_size(counts, i));
    if !out.is_null() {
        unsafe { *out = size };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_quickcast_island_place(
    grow: u32,
    corner_x: f32,
    corner_y: f32,
    w: f32,
    h: f32,
    bounds: *const [f32; 4],
    screen_w: f32,
    screen_h: f32,
    out: *mut IslandPlace,
) {
    let place = unsafe { bounds.as_ref() }.map_or_else(IslandPlace::default, |b| {
        island_place(grow, [corner_x, corner_y], [w, h], *b, [screen_w, screen_h])
    });
    if !out.is_null() {
        unsafe { *out = place };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_quickcast_island_corner(
    grow: u32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    screen_w: f32,
    screen_h: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let [cx, cy] = island_corner(grow, [x, y, w, h], [screen_w, screen_h]);
    if !out_x.is_null() {
        unsafe { *out_x = cx };
    }
    if !out_y.is_null() {
        unsafe { *out_y = cy };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spell_quickcast_content_start_y(
    body_y0: f32,
    body_h: f32,
    inner_pad: f32,
    content_h: f32,
    display_offset: f32,
    grow_from_bottom: u8,
) -> f32 {
    quickcast_content_start_y(
        body_y0,
        body_h,
        inner_pad,
        content_h,
        display_offset,
        grow_from_bottom != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spell_quickcast_adjust_scroll_offset(
    cur_offset: f32,
    prev_max_offset: f32,
    new_max_offset: f32,
    grow_from_bottom: u8,
    reset_anchor: u8,
) -> f32 {
    quickcast_adjust_scroll_offset(
        cur_offset,
        prev_max_offset,
        new_max_offset,
        grow_from_bottom != 0,
        reset_anchor != 0,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_encode_loadout(
    entries: *const LoadoutEntry,
    count: u32,
    out_buf: *mut u8,
    out_cap: u32,
) -> u32 {
    let src = unsafe { slice_from_raw(entries, count) };
    let dst = unsafe { bytes_from_raw_mut(out_buf, out_cap as usize) };
    encode_loadout(src, dst) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_decode_loadout(
    data: *const u8,
    len: u32,
    out_entries: *mut LoadoutEntry,
    out_cap: u32,
) -> u32 {
    let src = unsafe { bytes_from_raw(data, len as usize) };
    let dst = unsafe { slice_from_raw_mut(out_entries, out_cap) };
    decode_loadout(src, dst) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_encode_qb_loadout(
    slots: *const QbSlotEntry,
    count: u32,
    out_buf: *mut u8,
    out_cap: u32,
) -> u32 {
    let src = unsafe { slice_from_raw(slots, count) };
    let dst = unsafe { bytes_from_raw_mut(out_buf, out_cap as usize) };
    encode_qb_loadout(src, dst) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_decode_qb_loadout(
    data: *const u8,
    len: u32,
    out_slots: *mut QbSlotEntry,
    out_cap: u32,
) -> u32 {
    let src = unsafe { bytes_from_raw(data, len as usize) };
    let dst = unsafe { slice_from_raw_mut(out_slots, out_cap) };
    decode_qb_loadout(src, dst) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_encode_radial(
    slots: *const RadialSlotEntry,
    count: u32,
    out_buf: *mut u8,
    out_cap: u32,
) -> u32 {
    let src = unsafe { slice_from_raw(slots, count) };
    let dst = unsafe { bytes_from_raw_mut(out_buf, out_cap as usize) };
    encode_radial(src, dst) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_decode_radial(
    data: *const u8,
    len: u32,
    out_slots: *mut RadialSlotEntry,
    out_cap: u32,
) -> u32 {
    let src = unsafe { bytes_from_raw(data, len as usize) };
    let dst = unsafe { slice_from_raw_mut(out_slots, out_cap) };
    decode_radial(src, dst) as u32
}

/// Whether a right-click on a Quickcast spell casts it on the caster at once (1) or opens its menu (0).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spell_quickcast_right_click_self(
    enabled: u8,
    shift: u8,
    uses_left: u8,
    target_type: u16,
    hostile: u8,
) -> u8 {
    if quickcast_right_click_self(enabled != 0, shift != 0, uses_left, target_type, hostile != 0) {
        1
    } else {
        0
    }
}

/// Encode an auto-buff sequence to compact ASCII; returns the bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_encode_buff_seq(
    steps: *const BuffStep,
    count: u32,
    out_buf: *mut u8,
    out_cap: u32,
) -> u32 {
    let src = unsafe { slice_from_raw(steps, count) };
    let dst = unsafe { bytes_from_raw_mut(out_buf, out_cap as usize) };
    encode_buff_seq(src, dst) as u32
}

/// Decode an auto-buff sequence; returns the steps written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_decode_buff_seq(
    data: *const u8,
    len: u32,
    out_steps: *mut BuffStep,
    out_cap: u32,
) -> u32 {
    let src = unsafe { bytes_from_raw(data, len as usize) };
    let dst = unsafe { slice_from_raw_mut(out_steps, out_cap) };
    decode_buff_seq(src, dst) as u32
}

/// What a sequence's hotkey does: a `BUFF_KEY_*` action.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_spell_buff_key_action(running: u8, same_sequence: u8) -> u8 {
    buff_key_action(running != 0, same_sequence != 0)
}

/// Start a run over `count` steps in `out_run`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_buff_run_start(count: u16, out_run: *mut BuffRun) {
    if !out_run.is_null() {
        unsafe { *out_run = buff_run_start(count) };
    }
}

/// Advance a run; returns a `BUFF_ACT_*` action (none for a null run).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spell_buff_run_tick(
    run: *mut BuffRun,
    now_ms: i64,
    uses_left: u8,
    stall_ms: i64,
) -> u8 {
    match unsafe { run.as_mut() } {
        Some(r) => buff_run_tick(r, now_ms, uses_left, stall_ms),
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_buff_seq_codec_and_run_are_null_safe() {
        use cx_core::services::autobuff::{BUFF_ACT_CAST, BUFF_ACT_DONE, BUFF_ACT_NONE};
        unsafe {
            let steps = [BuffStep {
                spell_id: 102,
                class_idx: 1,
                domain_level: 0,
                meta: 2,
                flags: 0,
                ..BuffStep::default()
            }];
            let mut buf = [0u8; 32];
            let n = cxrs_spell_encode_buff_seq(steps.as_ptr(), 1, buf.as_mut_ptr(), 32);
            assert_eq!(&buf[..n as usize], b"102,1,0,2,0");
            let mut back = [BuffStep::default(); 2];
            assert_eq!(cxrs_spell_decode_buff_seq(buf.as_ptr(), n, back.as_mut_ptr(), 2), 1);
            assert_eq!(back[0], steps[0]);
            assert_eq!(cxrs_spell_encode_buff_seq(core::ptr::null(), 0, core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_spell_decode_buff_seq(core::ptr::null(), 0, core::ptr::null_mut(), 0), 0);

            let mut run = BuffRun::default();
            cxrs_spell_buff_run_start(1, &mut run);
            assert_eq!(cxrs_spell_buff_run_tick(&mut run, 0, 1, 1000), BUFF_ACT_CAST);
            assert_eq!(cxrs_spell_buff_run_tick(&mut run, 10, 0, 1000), BUFF_ACT_NONE);
            assert_eq!(cxrs_spell_buff_run_tick(&mut run, 20, 0, 1000), BUFF_ACT_DONE);
            cxrs_spell_buff_run_start(1, core::ptr::null_mut());
            assert_eq!(cxrs_spell_buff_key_action(0, 0), 0);
            assert_eq!(cxrs_spell_buff_key_action(1, 1), 1);
            assert_eq!(cxrs_spell_buff_key_action(1, 0), 2);
            assert_eq!(cxrs_spell_quickcast_right_click_self(1, 0, 2, 0x02, 0), 1);
            assert_eq!(cxrs_spell_quickcast_right_click_self(1, 1, 2, 0x02, 0), 0);
            assert_eq!(cxrs_spell_buff_run_tick(core::ptr::null_mut(), 0, 1, 1000), BUFF_ACT_NONE);
        }
    }
    use cx_core::services::spellbook::{
        DISPATCH_ON_TARGET, MEM_OP_MEMORIZE, MEM_OP_UNMEMORIZE, QC_HIGHLIGHTED,
        RELEVANCE_RECOMMENDED, TARGET_CREATURE, TARGET_KIND_HOSTILE,
    };

    #[test]
    fn ffi_pack_unpack_and_null_safety() {
        unsafe {
            let packed = cxrs_spell_pack_id(412, 5, 3, 0x12, 1);
            let mut sp = 0u16;
            let mut cls = 0u8;
            let mut dom = 0u8;
            let mut meta = 0u8;
            let mut spont = 0u8;
            cxrs_spell_unpack_id(packed, &mut sp, &mut cls, &mut dom, &mut meta, &mut spont);
            assert_eq!((sp, cls, dom, meta, spont), (412, 5, 3, 0x12, 1));

            // Null out-pointers must not crash
            cxrs_spell_unpack_id(
                packed,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
            );
            assert_eq!(cxrs_spell_meta_cost(0x01, 2, 1, 3, 4, 1, 1), 2);
            assert_eq!(cxrs_spell_meta_cost(0x01, -1, 1, 3, 4, 1, 1), -1);
            assert_eq!(cxrs_spell_meta_cost(0x03, 2, 1, 3, 4, 1, 1), 0);
            assert_eq!(cxrs_spell_meta_valid_single(0x02), 1);
            assert_eq!(cxrs_spell_meta_valid_single(0x03), 0);
            assert_eq!(cxrs_spell_effective_level(3, 0x01, 0x03, 0x3f, 2, 1, 3, 4, 1, 1), 5);
            assert_eq!(cxrs_spell_effective_level(3, 0x01, 0x03, 0x3f, -1, 1, 3, 4, 1, 1), 2);
            assert_eq!(cxrs_spell_effective_level(0, 0x01, 0x03, 0x3f, -1, 1, 3, 4, 1, 1), u8::MAX);
            assert_eq!(cxrs_spell_effective_level(3, 0x03, 0x03, 0x3f, 2, 1, 3, 4, 1, 1), u8::MAX);
        }
    }

    #[test]
    fn ffi_classify_diff_radial_and_quickcast() {
        unsafe {
            let mut rel = 0u8;
            let mut disp = 0u8;
            cxrs_spell_classify_target(TARGET_KIND_HOSTILE, TARGET_CREATURE, 1, &mut rel, &mut disp);
            assert_eq!((rel, disp), (RELEVANCE_RECOMMENDED, DISPATCH_ON_TARGET));
            cxrs_spell_classify_target(
                TARGET_KIND_HOSTILE,
                TARGET_CREATURE,
                1,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
            );

            let cur = [MemSlot { spell_id: 5, meta: 0, is_domain: 0, readied: 1, _pad: 0 }];
            let des = [DesiredSpell { spell_id: 9, meta: 0, is_domain: 0, _pad0: 0, _pad1: 0 }];
            let mut ops = [MemOp::default(); 4];
            let n = cxrs_spell_plan_level_diff(cur.as_ptr(), 1, des.as_ptr(), 1, ops.as_mut_ptr(), 4);
            assert_eq!(n, 2);
            assert_eq!(ops[0].kind, MEM_OP_UNMEMORIZE);
            assert_eq!(ops[1].kind, MEM_OP_MEMORIZE);
            assert_eq!(
                cxrs_spell_plan_level_diff(
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null_mut(),
                    0
                ),
                0
            );

            assert_eq!(cxrs_spell_radial_cycle_page(0, 4, -1), 3);
            assert_eq!(cxrs_spell_radial_key_to_wedge(49, 8), 0);
            assert_eq!(cxrs_spell_radial_hit(0.0, -50.0, 10.0, 100.0, 8), 0);
            let mut x = 0.0f32;
            let mut y = 0.0f32;
            cxrs_spell_radial_wedge_center(0, 8, 50.0, &mut x, &mut y);
            assert_eq!((x, y), (0.0, -50.0));
            cxrs_spell_radial_wedge_center(0, 8, 50.0, core::ptr::null_mut(), core::ptr::null_mut());

            let hay = b"Fireball";
            let ndl = b"BALL";
            assert_eq!(cxrs_spell_ascii_contains_ci(hay.as_ptr(), hay.len() as u32, ndl.as_ptr(), ndl.len() as u32), 1);
            assert_eq!(cxrs_spell_ascii_contains_ci(core::ptr::null(), 0, core::ptr::null(), 0), 1);
            assert_eq!(cxrs_spell_quickcast_visible(2, 1, 0, 0, RELEVANCE_RECOMMENDED, 1), QC_HIGHLIGHTED);
            assert_eq!(cxrs_spell_quickcast_hit_takes_pointer(1, 1, 1, 0, 0, 0, 0), 0);
            assert_eq!(cxrs_spell_quickcast_hit_takes_pointer(1, 1, 1, 1, 0, 0, 0), 1);
            assert_eq!(cxrs_spell_quickcast_wheel_consumes(1, 1, 0), 0);
            assert_eq!(cxrs_spell_quickcast_wheel_consumes(1, 1, 1), 1);
            let mut bands = QuickcastChromeBands::default();
            cxrs_spell_quickcast_chrome_bands(10.0, 400.0, 20.0, 4.0, 1, &mut bands);
            assert_eq!((bands.body_y0, bands.body_y1, bands.meta_y0, bands.meta_y1), (10.0, 376.0, 380.0, 400.0));
            cxrs_spell_quickcast_chrome_bands(10.0, 400.0, 20.0, 4.0, 1, core::ptr::null_mut());
            let counts = [0u32, 1, 0, 0, 1, 0, 0, 0, 0, 0];
            assert_eq!(cxrs_spell_quickcast_measure_content_height(counts.as_ptr(), 10, 0, 240.0, 1.0), 102.0);
            assert_eq!(cxrs_spell_quickcast_measure_content_height(core::ptr::null(), 0, 1, 240.0, 1.0), 0.0);
            assert_eq!(cxrs_spell_quickcast_content_start_y(10.0, 300.0, 4.0, 102.0, 0.0, 1), 212.0);
            assert_eq!(cxrs_spell_quickcast_adjust_scroll_offset(0.0, 0.0, 80.0, 1, 0), 80.0);

            let mut size = IslandSize::default();
            let mut place = IslandPlace::default();
            let input = IslandIn { max_w: 1280.0, max_h: 720.0, scale: 1.0, compact: 1, ..IslandIn::default() };
            cxrs_spell_quickcast_island_size(counts.as_ptr(), 10, &input, &mut size);
            assert_eq!((size.w, size.h), (80.5, 94.5));
            cxrs_spell_quickcast_island_size(core::ptr::null(), 0, core::ptr::null(), &mut size);
            assert_eq!(size, IslandSize::default());
            cxrs_spell_quickcast_island_size(counts.as_ptr(), 10, &input, core::ptr::null_mut());
            let bounds = [0.0f32, 0.0, 1280.0, 720.0];
            cxrs_spell_quickcast_island_place(0, 900.0, 600.0, 100.0, 50.0, &bounds, 1280.0, 720.0, &mut place);
            assert_eq!(place, IslandPlace { x: 800.0, y: 550.0, left: 1, up: 1 });
            cxrs_spell_quickcast_island_place(0, 900.0, 600.0, 100.0, 50.0, core::ptr::null(), 1280.0, 720.0, &mut place);
            assert_eq!(place, IslandPlace::default());
            let (mut cx, mut cy) = (0.0f32, 0.0f32);
            cxrs_spell_quickcast_island_corner(0, 800.0, 550.0, 100.0, 50.0, 1280.0, 720.0, &mut cx, &mut cy);
            assert_eq!((cx, cy), (900.0, 600.0));
            cxrs_spell_quickcast_island_corner(0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, core::ptr::null_mut(), core::ptr::null_mut());
        }
    }

    #[test]
    fn ffi_codecs_roundtrip_and_null_safe() {
        unsafe {
            let entries = [LoadoutEntry { level: 2, meta: 1, is_domain: 0, _pad: 0, spell_id: 77 }];
            let mut buf = [0u8; 64];
            let n = cxrs_spell_encode_loadout(entries.as_ptr(), 1, buf.as_mut_ptr(), 64);
            let mut out_e = [LoadoutEntry::default(); 2];
            let dn = cxrs_spell_decode_loadout(buf.as_ptr(), n, out_e.as_mut_ptr(), 2);
            assert_eq!(dn, 1);
            assert_eq!(out_e[0], entries[0]);
            assert_eq!(cxrs_spell_encode_loadout(core::ptr::null(), 0, core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_spell_decode_loadout(core::ptr::null(), 0, core::ptr::null_mut(), 0), 0);

            let qb = [QbSlotEntry {
                slot: 1,
                ty: 2,
                _pad0: 0,
                _pad1: 0,
                item: 3,
                item2: 4,
                param: -5,
                target: 6,
                spell: 7,
            }];
            let qn = cxrs_spell_encode_qb_loadout(qb.as_ptr(), 1, buf.as_mut_ptr(), 64);
            let mut out_q = [QbSlotEntry::default(); 2];
            let qdn = cxrs_spell_decode_qb_loadout(buf.as_ptr(), qn, out_q.as_mut_ptr(), 2);
            assert_eq!(qdn, 1);
            assert_eq!(out_q[0], qb[0]);

            let rad = [RadialSlotEntry {
                page: 1,
                wedge: 2,
                class_idx: 3,
                domain_level: 0,
                meta: 4,
                is_sla: 1,
                _pad0: 0,
                _pad1: 0,
                spell_id: 99,
            }];
            let rn = cxrs_spell_encode_radial(rad.as_ptr(), 1, buf.as_mut_ptr(), 64);
            let mut out_r = [RadialSlotEntry::default(); 2];
            let rdn = cxrs_spell_decode_radial(buf.as_ptr(), rn, out_r.as_mut_ptr(), 2);
            assert_eq!(rdn, 1);
            assert_eq!(out_r[0], rad[0]);
        }
    }
}
