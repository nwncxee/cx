//! C ABI exports for the Verus-verified Vulkan sync, barrier, descriptor-set cache,
//! and alias-group state machines (`cx_core::vk_{sync,barriers,set_cache,alias}`).
//!
//! All struct outputs are returned through out-pointers for Win64 ABI compliance.

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;

use cx_core::graphics::vk::alias::{AliasGroupState, AttachCheck, ClaimResult};
use cx_core::graphics::vk::frame_hold::FrameHold;
use cx_core::graphics::vk::barriers::{
    BarrierBatch, FlushSummary, ImageBarrierRec, MAX_BATCH_EPOCH, MAX_BUF_SLOTS, TransitionResult,
    layout_scope, mesh_scope, spirv_writable_storage_mask, to_async,
};
use cx_core::graphics::vk::set_cache::{BindingKey, SetCache, SetPoolBook};
use cx_core::graphics::vk::sync::{
    AsyncSubmitPlan, GraphicsSubmitPlan, MAX_SLOTS, MAX_TIMELINE, SlotLane, SlotPick,
    TimelineState, pick_async_family, pick_transfer_family,
};

// ============================================================================
// TimelineState + SlotLane + queue family pickers (vk_sync)
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_timeline_new() -> *mut TimelineState {
    Box::into_raw(Box::new(TimelineState::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_free(t: *mut TimelineState) {
    if !t.is_null() {
        unsafe { drop(Box::from_raw(t)) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_frame_hold_new() -> *mut FrameHold {
    Box::into_raw(Box::new(FrameHold::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_frame_hold_free(h: *mut FrameHold) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_frame_hold_open(h: *mut FrameHold, submits: i64) {
    if !h.is_null() {
        unsafe { (*h).open(submits) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_frame_hold_close(h: *mut FrameHold, end: i64) {
    if !h.is_null() {
        unsafe { (*h).close(end) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_frame_hold_is_open(h: *const FrameHold) -> u8 {
    if h.is_null() { 0 } else if unsafe { (*h).is_open() } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_frame_hold_visible(h: *mut FrameHold, completed: i64) -> i64 {
    if h.is_null() { completed } else { unsafe { (*h).visible(completed) } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_submits(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).submits } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_completed(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).completed } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_frames(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).frames } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_frame_end(t: *const TimelineState, idx: u32) -> i64 {
    if t.is_null() || (idx as usize) >= 2 {
        0
    } else {
        unsafe { (*t).frame_ends[idx as usize] }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_unjoined(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).unjoined } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_beside(t: *const TimelineState) -> u8 {
    if t.is_null() { 0 } else if unsafe { (*t).beside } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_on_async(t: *const TimelineState) -> u8 {
    if t.is_null() { 0 } else if unsafe { (*t).on_async } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_beside_now(t: *const TimelineState) -> u8 {
    if t.is_null() { 0 } else if unsafe { (*t).beside_now } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_async_submits(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).async_submits } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_async_completed(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).async_completed } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_async_waits(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).async_waits } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_transfer_submits(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).transfer_submits } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_transfer_completed(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).transfer_completed } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_shipped_join(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).shipped_join } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_next_stamp(t: *const TimelineState) -> i64 {
    if t.is_null() { 1 } else { unsafe { (*t).next_free_stamp() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_passed(t: *const TimelineState, value: i64) -> u8 {
    if t.is_null() { 0 } else if unsafe { (*t).passed(value) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_note_completed(t: *mut TimelineState, value: i64) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).note_completed(value) } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_note_async_completed(t: *mut TimelineState, value: i64) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).note_async_completed(value) } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_note_transfer_completed(t: *mut TimelineState, value: i64) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).note_transfer_completed(value) } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_begin_recording(
    t: *mut TimelineState,
    on_async: u8,
    beside_asked: u8,
) -> u8 {
    if t.is_null() {
        return 0;
    }
    if unsafe { (*t).begin_recording(on_async != 0, beside_asked != 0) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_end_recording_flags(t: *mut TimelineState) {
    if !t.is_null() {
        unsafe { (*t).end_recording_flags() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_plan_graphics(
    t: *const TimelineState,
    has_cb: u8,
    counted: u8,
    beside_asked: u8,
    out_plan: *mut GraphicsSubmitPlan,
) -> u8 {
    if t.is_null() || out_plan.is_null() {
        return 0;
    }
    let st = unsafe { &*t };
    if st.submits >= MAX_TIMELINE {
        return 0;
    }
    let plan = st.plan_graphics_submit(has_cb != 0, counted != 0, beside_asked != 0);
    unsafe { *out_plan = plan };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_commit_graphics(
    t: *mut TimelineState,
    plan: *const GraphicsSubmitPlan,
) {
    if t.is_null() || plan.is_null() {
        return;
    }
    let st = unsafe { &mut *t };
    if st.submits < MAX_TIMELINE {
        st.commit_graphics_submit(unsafe { *plan });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_plan_async(
    t: *const TimelineState,
    out_plan: *mut AsyncSubmitPlan,
) -> u8 {
    if t.is_null() || out_plan.is_null() {
        return 0;
    }
    let st = unsafe { &*t };
    if st.async_submits >= MAX_TIMELINE {
        return 0;
    }
    unsafe { *out_plan = st.plan_async_submit() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_commit_async(t: *mut TimelineState) -> i64 {
    if t.is_null() {
        return 0;
    }
    let st = unsafe { &mut *t };
    if st.async_submits < MAX_TIMELINE {
        st.commit_async_submit()
    } else {
        st.async_submits
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_plan_transfer(t: *const TimelineState) -> i64 {
    if t.is_null() {
        return 0;
    }
    let st = unsafe { &*t };
    if st.transfer_submits < MAX_TIMELINE {
        st.plan_transfer_submit()
    } else {
        st.transfer_submits
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_commit_transfer(t: *mut TimelineState) -> i64 {
    if t.is_null() {
        return 0;
    }
    let st = unsafe { &mut *t };
    if st.transfer_submits < MAX_TIMELINE {
        st.commit_transfer_submit()
    } else {
        st.transfer_submits
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_commit_async_transfer(t: *mut TimelineState) -> i64 {
    if t.is_null() {
        return 0;
    }
    let st = unsafe { &mut *t };
    if st.transfer_submits < MAX_TIMELINE {
        st.commit_async_transfer_submit()
    } else {
        st.transfer_submits
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_request_transfer_join(t: *mut TimelineState, value: i64) -> i64 {
    if t.is_null() {
        0
    } else {
        unsafe { (*t).request_transfer_join(value) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_wait_frame_value(t: *const TimelineState) -> i64 {
    if t.is_null() { 0 } else { unsafe { (*t).wait_frame_value() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_end_frame(t: *mut TimelineState) -> i64 {
    if t.is_null() {
        return 0;
    }
    let st = unsafe { &mut *t };
    if st.frames < MAX_TIMELINE {
        st.end_frame()
    } else {
        st.frames
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_acquire_slot(t: *const TimelineState) -> u32 {
    if t.is_null() { 0 } else { unsafe { (*t).acquire_slot as u32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_acquire_touched(t: *const TimelineState) -> u8 {
    if t.is_null() { 0 } else if unsafe { (*t).acquire_touched } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_set_acquire_touched(t: *mut TimelineState, v: u8) {
    if !t.is_null() {
        unsafe { (*t).acquire_touched = v != 0 };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_acquire_waited_by(t: *const TimelineState, slot: u32) -> i64 {
    if t.is_null() || (slot as usize) >= 3 {
        0
    } else {
        unsafe { (*t).acquire_waited_by[slot as usize] }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_next_acquire_slot(
    t: *const TimelineState,
    out_waited_by: *mut i64,
) -> u32 {
    if t.is_null() {
        return 0;
    }
    let (slot, wb) = unsafe { (*t).next_acquire_slot() };
    if !out_waited_by.is_null() {
        unsafe { *out_waited_by = wb };
    }
    slot as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_clear_acquire_waited(t: *mut TimelineState, slot: u32) {
    if !t.is_null() && (slot as usize) < 3 {
        unsafe { (*t).clear_acquire_waited(slot as usize) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_note_acquired(t: *mut TimelineState, slot: u32) {
    if !t.is_null() && (slot as usize) < 3 {
        unsafe { (*t).note_acquired(slot as usize) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_note_acquire_waited(t: *mut TimelineState) {
    if !t.is_null() {
        unsafe { (*t).note_acquire_waited() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_timeline_begin_unacquire(t: *mut TimelineState) -> u8 {
    if t.is_null() { 0 } else if unsafe { (*t).begin_unacquire() } { 1 } else { 0 }
}

// ---- SlotLane ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_slot_lane_new() -> *mut SlotLane {
    Box::into_raw(Box::new(SlotLane::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_slot_lane_free(s: *mut SlotLane) {
    if !s.is_null() {
        unsafe { drop(Box::from_raw(s)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_slot_lane_pick(
    s: *const SlotLane,
    completed: i64,
    out_pick: *mut SlotPick,
) {
    if s.is_null() || out_pick.is_null() {
        return;
    }
    unsafe { *out_pick = (*s).pick_slot(completed) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_slot_lane_push(s: *mut SlotLane) -> i32 {
    if s.is_null() {
        return -1;
    }
    let lane = unsafe { &mut *s };
    if lane.len >= MAX_SLOTS {
        return -1;
    }
    lane.push_slot() as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_slot_lane_mark_done(s: *mut SlotLane, idx: u32, value: i64) {
    if s.is_null() || value < 0 {
        return;
    }
    let lane = unsafe { &mut *s };
    if (idx as usize) < lane.len {
        lane.mark_done(idx as usize, value);
    }
}

// ---- Queue family pickers ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pick_async_family(
    flags: *const u32,
    counts: *const u32,
    len: usize,
) -> i32 {
    if len == 0 || flags.is_null() || counts.is_null() || len > i32::MAX as usize {
        return -1;
    }
    let fl = unsafe { core::slice::from_raw_parts(flags, len) };
    let ct = unsafe { core::slice::from_raw_parts(counts, len) };
    pick_async_family(fl, ct)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_pick_transfer_family(
    flags: *const u32,
    counts: *const u32,
    gran_w: *const u32,
    gran_h: *const u32,
    gran_d: *const u32,
    len: usize,
) -> i32 {
    if len == 0
        || flags.is_null()
        || counts.is_null()
        || gran_w.is_null()
        || gran_h.is_null()
        || gran_d.is_null()
        || len > i32::MAX as usize
    {
        return -1;
    }
    let fl = unsafe { core::slice::from_raw_parts(flags, len) };
    let ct = unsafe { core::slice::from_raw_parts(counts, len) };
    let gw = unsafe { core::slice::from_raw_parts(gran_w, len) };
    let gh = unsafe { core::slice::from_raw_parts(gran_h, len) };
    let gd = unsafe { core::slice::from_raw_parts(gran_d, len) };
    pick_transfer_family(fl, ct, gw, gh, gd)
}

// ============================================================================
// BarrierBatch + Scope + ToAsync (vk_barriers)
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_layout_scope(layout: u32, out_stages: *mut u64, out_access: *mut u64) {
    let (s, a) = layout_scope(layout);
    if !out_stages.is_null() {
        unsafe { *out_stages = s };
    }
    if !out_access.is_null() {
        unsafe { *out_access = a };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_mesh_scope(
    stages: u64,
    access: u64,
    mesh_stages: u64,
    out_stages: *mut u64,
    out_access: *mut u64,
) {
    let (s, a) = mesh_scope(stages, access, mesh_stages);
    if !out_stages.is_null() {
        unsafe { *out_stages = s };
    }
    if !out_access.is_null() {
        unsafe { *out_access = a };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_to_async(
    stages: u64,
    access: u64,
    out_stages: *mut u64,
    out_access: *mut u64,
) {
    let (s, a) = to_async(stages, access);
    if !out_stages.is_null() {
        unsafe { *out_stages = s };
    }
    if !out_access.is_null() {
        unsafe { *out_access = a };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_barriers_new(mesh_stages: u64) -> *mut BarrierBatch {
    Box::into_raw(Box::new(BarrierBatch::new(mesh_stages)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_free(b: *mut BarrierBatch) {
    if !b.is_null() {
        unsafe { drop(Box::from_raw(b)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_reset_buf(b: *mut BarrierBatch, slot: u32) {
    if !b.is_null() && (slot as usize) < MAX_BUF_SLOTS {
        unsafe { (*b).reset_buf(slot as usize) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_buf_epoch(b: *const BarrierBatch, slot: u32) -> i64 {
    if b.is_null() { -1 } else { unsafe { (*b).buf_epoch_of(slot as usize) } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_epoch(b: *const BarrierBatch) -> i64 {
    if b.is_null() { 0 } else { unsafe { (*b).epoch } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_queue_raw(
    b: *mut BarrierBatch,
    rec: *const ImageBarrierRec,
) -> i32 {
    if b.is_null() || rec.is_null() {
        return -1;
    }
    let batch = unsafe { &mut *b };
    if batch.img_bars.len() >= i32::MAX as usize {
        return -1;
    }
    batch.queue_raw(unsafe { *rec }) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_transition_image(
    b: *mut BarrierBatch,
    image_handle: u64,
    aspect_mask: u32,
    old_layout: u32,
    to_layout: u32,
    written: u8,
    window: u8,
    claimed: u8,
    bar_batch: i64,
    bar_at: i32,
    out_res: *mut TransitionResult,
) {
    if b.is_null() || out_res.is_null() {
        return;
    }
    let batch = unsafe { &mut *b };
    if batch.img_bars.len() >= i32::MAX as usize {
        return;
    }
    let res = batch.transition_image(
        image_handle,
        aspect_mask,
        old_layout,
        to_layout,
        written != 0,
        window != 0,
        claimed != 0,
        bar_batch,
        bar_at,
    );
    unsafe { *out_res = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_use_buffer(
    b: *mut BarrierBatch,
    slot: u32,
    stages: u64,
    access: u64,
    rendering: u8,
) {
    if b.is_null() || (slot as usize) >= MAX_BUF_SLOTS {
        return;
    }
    let batch = unsafe { &mut *b };
    if batch.epoch < MAX_BATCH_EPOCH {
        batch.use_buffer(slot as usize, stages, access, rendering != 0);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_use_buffer_checked(
    b: *mut BarrierBatch,
    slot: u32,
    stages: u64,
    access: u64,
    rendering: u8,
) -> u8 {
    if b.is_null() || (slot as usize) >= MAX_BUF_SLOTS {
        return 0;
    }
    let batch = unsafe { &mut *b };
    if batch.epoch < MAX_BATCH_EPOCH {
        batch.use_buffer_checked(slot as usize, stages, access, rendering != 0)
    } else if batch.has_pending() {
        cx_core::graphics::vk::barriers::USE_FLAG_HAS_PENDING
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_use_buffers(
    b: *mut BarrierBatch,
    slots: *const u32,
    stages: *const u64,
    accesses: *const u64,
    len: usize,
    rendering: u8,
) -> u8 {
    if b.is_null() {
        return 0;
    }
    let batch = unsafe { &mut *b };
    if len == 0 {
        return if batch.has_pending() {
            cx_core::graphics::vk::barriers::USE_FLAG_HAS_PENDING
        } else {
            0
        };
    }
    if slots.is_null() || stages.is_null() || accesses.is_null() {
        return if batch.has_pending() {
            cx_core::graphics::vk::barriers::USE_FLAG_HAS_PENDING
        } else {
            0
        };
    }
    if len > MAX_BUF_SLOTS || batch.epoch > MAX_BATCH_EPOCH - (len as i64) {
        return if batch.has_pending() {
            cx_core::graphics::vk::barriers::USE_FLAG_HAS_PENDING
        } else {
            0
        };
    }
    let s_slice = unsafe { core::slice::from_raw_parts(slots, len) };
    let st_slice = unsafe { core::slice::from_raw_parts(stages, len) };
    let ac_slice = unsafe { core::slice::from_raw_parts(accesses, len) };
    for &sl in s_slice {
        if (sl as usize) >= MAX_BUF_SLOTS {
            return if batch.has_pending() {
                cx_core::graphics::vk::barriers::USE_FLAG_HAS_PENDING
            } else {
                0
            };
        }
    }
    batch.use_buffers(s_slice, st_slice, ac_slice, rendering != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_spirv_writable_storage_mask(
    bytes: *const u8,
    bytes_len: usize,
    storage_base: u32,
) -> u32 {
    if bytes.is_null() || bytes_len < 20 || (bytes_len & 3) != 0 {
        return u32::MAX;
    }
    let raw = unsafe { core::slice::from_raw_parts(bytes, bytes_len) };
    let mut words = Vec::with_capacity(bytes_len / 4);
    for chunk in raw.chunks_exact(4) {
        words.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    spirv_writable_storage_mask(&words, storage_base)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_order(b: *mut BarrierBatch) {
    if b.is_null() {
        return;
    }
    let batch = unsafe { &mut *b };
    if batch.epoch < MAX_BATCH_EPOCH {
        batch.order();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_host_read(b: *mut BarrierBatch) {
    if !b.is_null() {
        unsafe { (*b).host_read() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_prepare_flush(
    b: *mut BarrierBatch,
    on_async: u8,
    out_summary: *mut FlushSummary,
) {
    if b.is_null() || out_summary.is_null() {
        return;
    }
    let batch = unsafe { &mut *b };
    let sum = batch.prepare_flush(on_async != 0);
    unsafe { *out_summary = sum };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_copy_imgs(
    b: *const BarrierBatch,
    dst: *mut ImageBarrierRec,
    cap: usize,
) -> usize {
    if b.is_null() || dst.is_null() || cap == 0 {
        return 0;
    }
    let imgs = unsafe { &(*b).img_bars };
    let n = imgs.len().min(cap);
    unsafe {
        core::ptr::copy_nonoverlapping(imgs.as_ptr(), dst, n);
    }
    n
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_drop(b: *mut BarrierBatch) {
    if b.is_null() {
        return;
    }
    let batch = unsafe { &mut *b };
    if batch.batch < MAX_BATCH_EPOCH {
        batch.drop_batch();
    }
}

// ============================================================================
// SetCache + SetPoolBook (vk_set_cache)
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_set_cache_new() -> *mut SetCache {
    Box::into_raw(Box::new(SetCache::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_cache_free(c: *mut SetCache) {
    if !c.is_null() {
        unsafe { drop(Box::from_raw(c)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_cache_try_get(
    c: *const SetCache,
    keys: *const BindingKey,
    len: usize,
    out_set: *mut u64,
) -> u8 {
    if c.is_null() || out_set.is_null() || (len > 0 && keys.is_null()) {
        return 0;
    }
    let slice = if len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(keys, len) }
    };
    match unsafe { (*c).try_get(slice) } {
        Some(s) => {
            unsafe { *out_set = s };
            1
        }
        None => {
            unsafe { *out_set = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_cache_try_get_hashed(
    c: *const SetCache,
    keys: *const BindingKey,
    len: usize,
    hash: u32,
    out_set: *mut u64,
) -> u8 {
    if c.is_null() || out_set.is_null() || (len > 0 && keys.is_null()) {
        return 0;
    }
    let slice = if len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(keys, len) }
    };
    match unsafe { (*c).try_get_hashed(slice, hash) } {
        Some(s) => {
            unsafe { *out_set = s };
            1
        }
        None => {
            unsafe { *out_set = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_cache_add(
    c: *mut SetCache,
    keys: *const BindingKey,
    len: usize,
    set: u64,
) -> u8 {
    if c.is_null() || (len > 0 && keys.is_null()) {
        return 0;
    }
    let slice = if len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(keys, len) }
    };
    if unsafe { (*c).add(slice, set) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_cache_add_hashed(
    c: *mut SetCache,
    keys: *const BindingKey,
    len: usize,
    hash: u32,
    set: u64,
) -> u8 {
    if c.is_null() || (len > 0 && keys.is_null()) {
        return 0;
    }
    let slice = if len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(keys, len) }
    };
    if unsafe { (*c).add_hashed(slice, hash, set) } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_cache_clear(c: *mut SetCache) {
    if !c.is_null() {
        unsafe { (*c).clear() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_cache_invalidate_object(c: *mut SetCache, obj: u64) {
    if !c.is_null() {
        unsafe { (*c).invalidate_object(obj) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_cache_invalidate_sampler(c: *mut SetCache, sampler: u64) {
    if !c.is_null() {
        unsafe { (*c).invalidate_sampler(sampler) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_set_pool_new(initial_pool: u64) -> *mut SetPoolBook {
    Box::into_raw(Box::new(SetPoolBook::new(initial_pool)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_free(p: *mut SetPoolBook) {
    if !p.is_null() {
        unsafe { drop(Box::from_raw(p)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_current(p: *const SetPoolBook) -> u64 {
    if p.is_null() { 0 } else { unsafe { (*p).pool } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_left(p: *const SetPoolBook) -> u32 {
    if p.is_null() { 0 } else { unsafe { (*p).left } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_stale(p: *const SetPoolBook) -> u8 {
    if p.is_null() { 0 } else if unsafe { (*p).stale } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_mark_stale(p: *mut SetPoolBook) {
    if !p.is_null() {
        unsafe { (*p).stale = true };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_consume(p: *mut SetPoolBook) {
    if !p.is_null() {
        let book = unsafe { &mut *p };
        if book.left > 0 {
            book.consume_set();
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_take_retired(p: *mut SetPoolBook) -> i32 {
    if p.is_null() { 0 } else { unsafe { (*p).take_retired() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_take_spare(
    p: *mut SetPoolBook,
    completed: i64,
    out_pool: *mut u64,
) -> u8 {
    if p.is_null() || out_pool.is_null() {
        return 0;
    }
    match unsafe { (*p).take_spare_if_passed(completed) } {
        Some(pool) => {
            unsafe { *out_pool = pool };
            1
        }
        None => {
            unsafe { *out_pool = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_install_fresh(
    p: *mut SetPoolBook,
    fresh_pool: u64,
    retire_at: i64,
) {
    if !p.is_null() {
        unsafe { (*p).install_fresh_pool(fresh_pool, retire_at) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_pop_spare(
    p: *mut SetPoolBook,
    out_pool: *mut u64,
) -> u8 {
    if p.is_null() || out_pool.is_null() {
        return 0;
    }
    match unsafe { (*p).spare.pop() } {
        Some(sp) => {
            unsafe { *out_pool = sp.pool };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_cache_try_get(
    p: *const SetPoolBook,
    keys: *const BindingKey,
    len: usize,
    out_set: *mut u64,
) -> u8 {
    if p.is_null() {
        return 0;
    }
    unsafe { cxrs_vk_set_cache_try_get(&(*p).cache, keys, len, out_set) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_cache_add(
    p: *mut SetPoolBook,
    keys: *const BindingKey,
    len: usize,
    set: u64,
) -> u8 {
    if p.is_null() {
        return 0;
    }
    unsafe { cxrs_vk_set_cache_add(&mut (*p).cache, keys, len, set) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_invalidate_object(p: *mut SetPoolBook, obj: u64) {
    if !p.is_null() {
        unsafe { (*p).invalidate_object(obj) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_set_pool_invalidate_sampler(p: *mut SetPoolBook, sampler: u64) {
    if !p.is_null() {
        unsafe { (*p).invalidate_sampler(sampler) };
    }
}

// ============================================================================
// AliasGroupState (vk_alias)
// ============================================================================

pub struct AliasGroupFfi {
    state: AliasGroupState,
    freed: Vec<u64>,
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_alias_new() -> *mut AliasGroupFfi {
    Box::into_raw(Box::new(AliasGroupFfi {
        state: AliasGroupState::new(),
        freed: Vec::new(),
    }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_free(g: *mut AliasGroupFfi) {
    if !g.is_null() {
        unsafe { drop(Box::from_raw(g)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_alloc(g: *const AliasGroupFfi) -> u64 {
    if g.is_null() { 0 } else { unsafe { (*g).state.alloc } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_size(g: *const AliasGroupFfi) -> u64 {
    if g.is_null() { 0 } else { unsafe { (*g).state.size } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_type_bits(g: *const AliasGroupFfi) -> u32 {
    if g.is_null() { 0 } else { unsafe { (*g).state.type_bits } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_owner(g: *const AliasGroupFfi) -> u32 {
    if g.is_null() { 0 } else { unsafe { (*g).state.owner } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_behind_count(g: *const AliasGroupFfi) -> u32 {
    if g.is_null() { 0 } else { unsafe { (*g).state.behind.len() as u32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_shrink(g: *const AliasGroupFfi) -> u8 {
    if g.is_null() { 0 } else if unsafe { (*g).state.shrink } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_clear_shrink(g: *mut AliasGroupFfi) {
    if !g.is_null() {
        unsafe { (*g).state.shrink = false };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_move_back(g: *const AliasGroupFfi) -> u8 {
    if g.is_null() { 0 } else if unsafe { (*g).state.move_back } { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_set_move_back(g: *mut AliasGroupFfi, v: u8) {
    if !g.is_null() {
        unsafe { (*g).state.move_back = v != 0 };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_attach_check(
    g: *const AliasGroupFfi,
    req_size: u64,
    req_align: u64,
    req_type_bits: u32,
    out_check: *mut AttachCheck,
) {
    if g.is_null() || out_check.is_null() {
        return;
    }
    unsafe { *out_check = (*g).state.attach_check(req_size, req_align, req_type_bits) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_add_member(g: *mut AliasGroupFfi) -> u32 {
    if g.is_null() {
        return 0;
    }
    let st = unsafe { &mut (*g).state };
    if st.next_member_id < u32::MAX {
        st.add_member()
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_bind_member(g: *mut AliasGroupFfi, member_id: u32) {
    if !g.is_null() && member_id != 0 {
        unsafe { (*g).state.bind_member(member_id) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_rehome_install(
    g: *mut AliasGroupFfi,
    new_alloc: u64,
    new_size: u64,
    new_align: u64,
    new_type_bits: u32,
) {
    if !g.is_null() {
        unsafe { (*g).state.rehome_install(new_alloc, new_size, new_align, new_type_bits) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_rehome_should_skip(
    g: *const AliasGroupFfi,
    member_id: u32,
    fresh_id: u32,
) -> u8 {
    if g.is_null() {
        0
    } else if unsafe { (*g).state.rehome_should_skip(member_id, fresh_id) } {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_rehome_finish(g: *mut AliasGroupFfi) {
    if !g.is_null() {
        let f = unsafe { &mut *g };
        f.state.rehome_finish(&mut f.freed);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_remove_member(g: *mut AliasGroupFfi, member_id: u32) {
    if !g.is_null() && member_id != 0 {
        unsafe { (*g).state.remove_member(member_id) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_leave_member(g: *mut AliasGroupFfi, member_id: u32) -> u8 {
    if g.is_null() || member_id == 0 {
        return 0;
    }
    let f = unsafe { &mut *g };
    if f.state.leave_member(member_id, &mut f.freed) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_pop_freed(g: *mut AliasGroupFfi, out_alloc: *mut u64) -> u8 {
    if g.is_null() || out_alloc.is_null() {
        return 0;
    }
    match unsafe { (*g).freed.pop() } {
        Some(a) => {
            unsafe { *out_alloc = a };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_claim(
    g: *mut AliasGroupFfi,
    member_id: u32,
    to_layout: u32,
    writes: u8,
    out_res: *mut ClaimResult,
) {
    if g.is_null() || out_res.is_null() {
        return;
    }
    let res = unsafe { (*g).state.claim(member_id, to_layout, writes != 0) };
    unsafe { *out_res = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_end_frame(g: *mut AliasGroupFfi) {
    if !g.is_null() {
        unsafe { (*g).state.end_frame() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_alias_on_undo(g: *mut AliasGroupFfi, member_id: u32) {
    if !g.is_null() {
        unsafe { (*g).state.on_undo(member_id) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::graphics::vk::alias::{CLAIM_FAULT_DISCARD_UNREAD, CLAIM_FAULT_READ_AFTER_LOST};
    use cx_core::graphics::vk::barriers::{
        ACCESS_SHADER_STORAGE_READ, ACCESS_SHADER_STORAGE_WRITE, LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        LAYOUT_SHADER_READ_ONLY_OPTIMAL, LAYOUT_UNDEFINED, STAGE_COMPUTE_SHADER, STAGE_VERTEX_SHADER,
    };

    #[test]
    fn ffi_vk_state_roundtrip() {
        unsafe {
            // Timeline + SlotLane
            let tl = cxrs_vk_timeline_new();
            assert_eq!(cxrs_vk_timeline_next_stamp(tl), 1);
            let mut ap = AsyncSubmitPlan { wait_graphics: 0, signal_async: 0 };
            assert_eq!(cxrs_vk_timeline_plan_async(tl, &mut ap), 1);
            assert_eq!(cxrs_vk_timeline_commit_async(tl), 1);
            assert_eq!(cxrs_vk_timeline_next_stamp(tl), 2);
            let mut gp = GraphicsSubmitPlan { signal_value: 0, join_async: 0, join_transfer: 0, beside: 0 };
            assert_eq!(cxrs_vk_timeline_plan_graphics(tl, 1, 1, 1, &mut gp), 1);
            assert_eq!(gp.beside, 1);
            cxrs_vk_timeline_commit_graphics(tl, &gp);
            assert_eq!(cxrs_vk_timeline_plan_graphics(tl, 1, 1, 1, &mut gp), 1);
            assert_eq!(gp.beside, 0);
            assert_eq!(gp.join_async, 1);
            cxrs_vk_timeline_commit_graphics(tl, &gp);
            assert_eq!(cxrs_vk_timeline_submits(tl), 2);
            cxrs_vk_timeline_free(tl);

            // FrameHold: a side submit inside a frame's recording stays hidden until the frame finishes
            let fh = cxrs_vk_frame_hold_new();
            assert_eq!(cxrs_vk_frame_hold_is_open(fh), 0);
            cxrs_vk_frame_hold_open(fh, 10);
            assert_eq!(cxrs_vk_frame_hold_is_open(fh), 1);
            assert_eq!(cxrs_vk_frame_hold_visible(fh, 11), 10);
            cxrs_vk_frame_hold_close(fh, 12);
            assert_eq!(cxrs_vk_frame_hold_visible(fh, 11), 10);
            assert_eq!(cxrs_vk_frame_hold_visible(fh, 12), 12);
            cxrs_vk_frame_hold_free(fh);
            assert_eq!(cxrs_vk_frame_hold_visible(core::ptr::null_mut(), 5), 5);

            let lane = cxrs_vk_slot_lane_new();
            let mut pick = SlotPick { kind: 0, idx: 0, wait_value: 0 };
            cxrs_vk_slot_lane_pick(lane, 0, &mut pick);
            assert_eq!(pick.kind, 1);
            assert_eq!(cxrs_vk_slot_lane_push(lane), 0);
            cxrs_vk_slot_lane_mark_done(lane, 0, 2);
            cxrs_vk_slot_lane_pick(lane, 2, &mut pick);
            assert_eq!(pick.kind, 0);
            assert_eq!(pick.idx, 0);
            cxrs_vk_slot_lane_free(lane);

            // Barriers
            let bars = cxrs_vk_barriers_new(0);
            cxrs_vk_barriers_reset_buf(bars, 3);
            assert_eq!(cxrs_vk_barriers_buf_epoch(bars, 3), -1);
            assert_eq!(cxrs_vk_barriers_epoch(bars), 0);
            assert_eq!(cxrs_vk_barriers_epoch(core::ptr::null()), 0);
            let mut tr = TransitionResult { queued: 0, acquired: 0, new_layout: 0, new_bar_batch: 0, new_bar_at: 0 };
            cxrs_vk_barriers_transition_image(bars, 42, 1, LAYOUT_UNDEFINED, LAYOUT_COLOR_ATTACHMENT_OPTIMAL, 0, 0, 0, -1, 0, &mut tr);
            assert_eq!(tr.queued, 1);
            cxrs_vk_barriers_use_buffer(bars, 3, STAGE_COMPUTE_SHADER, ACCESS_SHADER_STORAGE_WRITE, 0);
            cxrs_vk_barriers_use_buffer(bars, 3, STAGE_VERTEX_SHADER, ACCESS_SHADER_STORAGE_READ, 0);
            assert_eq!(cxrs_vk_barriers_epoch(bars), 1);
            let mut sum = FlushSummary { has_any: 0, has_mem: 0, img_count: 0, mem_src: 0, mem_src_access: 0, mem_dst: 0, mem_dst_access: 0 };
            cxrs_vk_barriers_prepare_flush(bars, 1, &mut sum);
            assert_eq!(sum.has_any, 1);
            assert_eq!(sum.img_count, 1);
            let mut rec = [ImageBarrierRec {
                image_handle: 0, src_stage: 0, src_access: 0, dst_stage: 0, dst_access: 0,
                old_layout: 0, new_layout: 0, src_queue_family: 0, dst_queue_family: 0,
                aspect_mask: 0, base_mip: 0, level_count: 0, base_layer: 0, layer_count: 0,
            }; 1];
            assert_eq!(cxrs_vk_barriers_copy_imgs(bars, rec.as_mut_ptr(), 1), 1);
            assert_eq!(rec[0].image_handle, 42);
            cxrs_vk_barriers_drop(bars);

            // Batched & checked buffer barriers: read-after-read does not order; write-after-read does.
            cxrs_vk_barriers_reset_buf(bars, 4);
            cxrs_vk_barriers_reset_buf(bars, 5);
            let slots = [4u32, 5u32];
            let stages = [STAGE_VERTEX_SHADER, STAGE_VERTEX_SHADER];
            let ro = [ACCESS_SHADER_STORAGE_READ, ACCESS_SHADER_STORAGE_READ];
            assert_eq!(cxrs_vk_barriers_use_buffers(bars, slots.as_ptr(), stages.as_ptr(), ro.as_ptr(), 2, 0), 0);
            assert_eq!(cxrs_vk_barriers_use_buffers(bars, slots.as_ptr(), stages.as_ptr(), ro.as_ptr(), 2, 0), 0);
            let rw_flag = cxrs_vk_barriers_use_buffer_checked(bars, 4, STAGE_COMPUTE_SHADER, ACCESS_SHADER_STORAGE_WRITE, 0);
            assert_eq!(rw_flag, 3);
            cxrs_vk_barriers_drop(bars);
            assert_eq!(cxrs_vk_spirv_writable_storage_mask(core::ptr::null(), 0, 64), u32::MAX);

            cxrs_vk_barriers_free(bars);

            // SetPoolBook
            let pool = cxrs_vk_set_pool_new(55);
            let k = [BindingKey { binding: 0, desc_type: 1, layout: 5, _pad: 0, object: 9, sampler: 1, offset: 0, range: 0 }];
            let k2 = [BindingKey { binding: 0, desc_type: 1, layout: 5, _pad: 0, object: 10, sampler: 2, offset: 0, range: 0 }];
            assert_eq!(cxrs_vk_set_pool_cache_add(pool, k.as_ptr(), 1, 777), 1);
            assert_eq!(cxrs_vk_set_pool_cache_add(pool, k2.as_ptr(), 1, 888), 1);
            let mut got = 0u64;
            assert_eq!(cxrs_vk_set_pool_cache_try_get(pool, k.as_ptr(), 1, &mut got), 1);
            assert_eq!(got, 777);
            cxrs_vk_set_pool_invalidate_object(pool, 9);
            assert_eq!(cxrs_vk_set_pool_cache_try_get(pool, k.as_ptr(), 1, &mut got), 0);
            assert_eq!(cxrs_vk_set_pool_cache_try_get(pool, k2.as_ptr(), 1, &mut got), 1);
            assert_eq!(got, 888);
            cxrs_vk_set_pool_invalidate_sampler(pool, 2);
            assert_eq!(cxrs_vk_set_pool_cache_try_get(pool, k2.as_ptr(), 1, &mut got), 0);
            assert_eq!(cxrs_vk_set_pool_stale(pool), 0);
            cxrs_vk_set_pool_install_fresh(pool, 66, 5);
            let mut sp = 0u64;
            assert_eq!(cxrs_vk_set_pool_take_spare(pool, 4, &mut sp), 0);
            assert_eq!(cxrs_vk_set_pool_take_spare(pool, 5, &mut sp), 1);
            assert_eq!(sp, 55);
            cxrs_vk_set_pool_free(pool);

            // SetCache direct invalidation
            let cache = cxrs_vk_set_cache_new();
            assert_eq!(cxrs_vk_set_cache_add(cache, k.as_ptr(), 1, 101), 1);
            assert_eq!(cxrs_vk_set_cache_add(cache, k2.as_ptr(), 1, 202), 1);
            cxrs_vk_set_cache_invalidate_object(cache, 9);
            assert_eq!(cxrs_vk_set_cache_try_get(cache, k.as_ptr(), 1, &mut got), 0);
            assert_eq!(cxrs_vk_set_cache_try_get(cache, k2.as_ptr(), 1, &mut got), 1);
            cxrs_vk_set_cache_invalidate_sampler(cache, 2);
            assert_eq!(cxrs_vk_set_cache_try_get(cache, k2.as_ptr(), 1, &mut got), 0);
            cxrs_vk_set_cache_free(cache);

            // AliasGroup
            let g = cxrs_vk_alias_new();
            let m1 = cxrs_vk_alias_add_member(g);
            let m2 = cxrs_vk_alias_add_member(g);
            cxrs_vk_alias_rehome_install(g, 900, 1024, 64, 7);
            cxrs_vk_alias_bind_member(g, m1);
            cxrs_vk_alias_bind_member(g, m2);
            assert_eq!(cxrs_vk_alias_owner(g), 0);
            let mut cr = ClaimResult { claimed: 0, fault: 0, prev_owner: 0 };
            cxrs_vk_alias_claim(g, m1, LAYOUT_COLOR_ATTACHMENT_OPTIMAL, 1, &mut cr);
            assert_eq!(cr.claimed, 1);
            assert_eq!(cxrs_vk_alias_owner(g), m1);
            cxrs_vk_alias_claim(g, m2, LAYOUT_COLOR_ATTACHMENT_OPTIMAL, 1, &mut cr);
            assert_eq!(cr.fault, CLAIM_FAULT_DISCARD_UNREAD);
            assert_eq!(cxrs_vk_alias_owner(g), m2);
            cxrs_vk_alias_claim(g, m1, LAYOUT_SHADER_READ_ONLY_OPTIMAL, 0, &mut cr);
            assert_eq!(cr.fault, CLAIM_FAULT_READ_AFTER_LOST);
            cxrs_vk_alias_end_frame(g);
            assert_eq!(cxrs_vk_alias_owner(g), 0);
            assert_eq!(cxrs_vk_alias_leave_member(g, m1), 0);
            assert_eq!(cxrs_vk_alias_leave_member(g, m2), 1);
            let mut freed = 0u64;
            assert_eq!(cxrs_vk_alias_pop_freed(g, &mut freed), 1);
            assert_eq!(freed, 900);
            cxrs_vk_alias_free(g);
        }
    }
}
