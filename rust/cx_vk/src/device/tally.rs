//! Pipelines the frame thread built: the period line, the window after a loading
//! screen lifts and its by-feature line; and the device tally self-check.
//!
//! The decisions (what a hold change opens or closes, which counters a built pipeline bumps) are
//! cx_core's verified [`vk_tally_hold_transition`] and [`vk_tally_record_pipeline`]; this file keeps the
//! counters and writes the lines.

use alloc::string::String;
use alloc::vec::Vec;
use arrayvec::ArrayVec;
use core::fmt::Write;
use core::sync::atomic::Ordering;

use cx_core::graphics::vk::backend::{
    vk_tally_feature_of, vk_tally_hold_transition, vk_tally_record_pipeline, HOLD_TRANS_ENTER,
    HOLD_TRANS_ENTER_AND_CLOSE, HOLD_TRANS_LIFT, TALLY_FEATURE_COUNT, TALLY_MISSED_NAMED,
};
use cx_host::platform::clock::{monotonic_ticks, tick_frequency};
use cx_host::runtime::log::{global_always, global_info};
use cx_host::services::alloy::load_builds;

use crate::backend::{Backend, Shared};
use crate::device::timing;
use crate::error::{LineBuf, Outcome, TextOut};
use crate::types::{BufferDescFfi, BufferId, BufferUse, MemoryKind, NamedEntry, Op, OpCostFfi, SubmitFlags, UpdateBufferCmd, UploadTotals, OP_COUNT};

const FEATURES: usize = TALLY_FEATURE_COUNT as usize;
const NAMED: usize = TALLY_MISSED_NAMED as usize;

/// The passes the by-feature line counts, in [`vk_tally_feature_of`]'s order.
const FEATURE_NAMES: [&str; FEATURES] = ["grass", "particles", "environment probe", "CX windows"];

/// The window after a loading screen lifts in which a material pipeline built on the frame means the
/// prewarm missed it.
const AFTER_LIFT_SECONDS: f64 = 10.0;

/// Pipelines the frame thread built since the last period line, under the loading hold or past it, and
/// the material pipelines past it in the first seconds after a hold lifted.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    frame: i32,
    material: i32,
    held: i32,
    frame_ms: f64,
    worst_ms: f64,
    /// The tick the last hold lifted at, 0 once its window's line is written.
    lifted_at: i64,
    after_lift: i32,
    others_after_lift: i32,
    /// The loading hold is up: a pipeline built now is counted apart, as the hold's own work.
    pub(crate) under_hold: bool,
    /// The first material pipelines the window counted, by label (what the prewarm missed), and the first
    /// of the rest.
    missed: ArrayVec<String, NAMED>,
    others: ArrayVec<String, NAMED>,
    /// Per feature, the pipelines built from the last hold's start: under it, and on the frame in the
    /// window after it.
    feat_held: [i32; FEATURES],
    feat_frame: [i32; FEATURES],
}

impl Tally {
    /// Nothing counted, no hold.
    pub const fn new() -> Self {
        Self {
            frame: 0,
            material: 0,
            held: 0,
            frame_ms: 0.0,
            worst_ms: 0.0,
            lifted_at: 0,
            after_lift: 0,
            others_after_lift: 0,
            under_hold: false,
            missed: ArrayVec::new_const(),
            others: ArrayVec::new_const(),
            feat_held: [0; FEATURES],
            feat_frame: [0; FEATURES],
        }
    }
}

fn ms_since(ticks: i64) -> f64 {
    let f = tick_frequency();
    if f <= 0 {
        return 0.0;
    }
    (monotonic_ticks().saturating_sub(ticks)) as f64 * 1000.0 / f as f64
}

fn in_window(t: &Tally) -> bool {
    t.lifted_at != 0 && ms_since(t.lifted_at) < AFTER_LIFT_SECONDS * 1000.0
}

fn plural(n: i32) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// Sets the hold (every frame): the frame it lifts opens the window; the frame the
/// next begins closes a window still open and restarts the per-feature counts.
pub(crate) fn set_under_hold(b: &mut Backend, value: bool) {
    let t = &mut b.dev.tally;
    match vk_tally_hold_transition(t.under_hold, value, t.lifted_at != 0) {
        HOLD_TRANS_LIFT => {
            // 0 means "no window", so a clock that reads 0 is nudged.
            t.lifted_at = monotonic_ticks().max(1);
            t.after_lift = 0;
            t.others_after_lift = 0;
            t.missed.clear();
            t.others.clear();
        }
        HOLD_TRANS_ENTER_AND_CLOSE => {
            close_window(t);
            t.feat_held = [0; FEATURES];
            t.feat_frame = [0; FEATURES];
        }
        HOLD_TRANS_ENTER => {
            t.feat_held = [0; FEATURES];
            t.feat_frame = [0; FEATURES];
        }
        _ => {}
    }
    t.under_hold = value;
}

/// One pipeline the frame thread just built, from tick `since`; `material` for one the
/// area's prewarm owns, named `what`. Pipeline builds are cold: a label is copied only for the first few
/// of a window.
pub(crate) fn tallied(b: &mut Backend, since: i64, material: bool, what: &str) {
    let ms = ms_since(since);
    load_builds::built_here(ms, format_args!("pipeline {what}"));
    record(b, ms, material, what);
}

/// One pipeline linked from parts that a worker built, as the frame thread did from tick `since`: the worker's, like one it
/// built whole.
pub(crate) fn linked(b: &mut Backend, since: i64, what: &str) {
    load_builds::built_here(ms_since(since), format_args!("pipeline {what}"));
    taken_in(b, what);
}

/// One pipeline a worker built, taken in as `what`: the hold's work while it is up, and at no time a frame's.
pub(crate) fn taken_in(b: &mut Backend, what: &str) {
    if b.dev.tally.under_hold {
        record(b, 0.0, false, what);
    }
}

fn record(b: &mut Backend, ms: f64, material: bool, what: &str) {
    let window = in_window(&b.dev.tally);
    let t = &mut b.dev.tally;
    let feat = vk_tally_feature_of(what.as_bytes());
    let plan = vk_tally_record_pipeline(t.under_hold, window, material, feat, t.missed.len() as i32, t.others.len() as i32);
    let fi = usize::try_from(feat).ok().filter(|&f| f < FEATURES);
    if plan.inc_held != 0 {
        t.held = t.held.saturating_add(1);
        if let (1, Some(f)) = (plan.inc_feat_held, fi) {
            t.feat_held[f] = t.feat_held[f].saturating_add(1);
        }
        return;
    }
    if let (1, Some(f)) = (plan.inc_feat_frame, fi) {
        t.feat_frame[f] = t.feat_frame[f].saturating_add(1);
    }
    t.frame = t.frame.saturating_add(1);
    t.frame_ms += ms;
    if ms > t.worst_ms {
        t.worst_ms = ms;
    }
    if plan.inc_material != 0 {
        t.material = t.material.saturating_add(1);
    }
    if plan.inc_after_lift != 0 {
        t.after_lift = t.after_lift.saturating_add(1);
        if plan.push_missed != 0 {
            let _ = t.missed.try_push(String::from(what));
        }
    }
    if plan.inc_others_after_lift != 0 {
        t.others_after_lift = t.others_after_lift.saturating_add(1);
        if plan.push_others != 0 {
            let _ = t.others.try_push(String::from(what));
        }
    }
}

fn write_feature_line(t: &Tally, out: &mut dyn Write) {
    let _ = write!(out, "[vkpipe] by feature, from the hold to {AFTER_LIFT_SECONDS:.0} s after it: ");
    for (i, name) in FEATURE_NAMES.iter().enumerate() {
        let sep = if i == 0 { "" } else { "; " };
        let _ = write!(out, "{sep}{name} {} under the hold, {} on the frame", t.feat_held[i], t.feat_frame[i]);
    }
}

/// The by-feature line the window after a lift closes with.
pub(crate) fn feature_line(_sh: &Shared, b: &Backend, out: &mut TextOut<'_>) {
    write_feature_line(&b.dev.tally, out);
}

fn join(out: &mut String, names: &[String]) {
    for (i, n) in names.iter().enumerate() {
        if i > 0 {
            out.push_str("; ");
        }
        out.push_str(n);
    }
}

/// The window's lines to the log (pipelines, features, shader compiles), and the window shut.
/// Once per loading screen, so it may allocate.
fn close_window(t: &mut Tally) {
    let mut line = String::new();
    let _ = write!(
        line,
        "VkBackend: [vkpipe] after the loading screen: {} material pipeline{} built on the frame in the first {AFTER_LIFT_SECONDS:.0} s",
        t.after_lift,
        plural(t.after_lift)
    );
    if !t.missed.is_empty() {
        line.push_str(", the first ");
        join(&mut line, &t.missed);
    }
    let _ = write!(line, "; {} other pipeline{}", t.others_after_lift, plural(t.others_after_lift));
    if !t.others.is_empty() {
        line.push_str(", the first ");
        join(&mut line, &t.others);
    }
    global_always(&line);
    line.clear();
    line.push_str("VkBackend: ");
    write_feature_line(t, &mut line);
    global_always(&line);
    let fresh = crate::toolchain::Toolchain::get().map_or(0, |tc| tc.fresh.load(Ordering::Relaxed));
    let mut l = LineBuf::new();
    let _ = write!(l, "VkBackend: [vkshader] {fresh} shader stage{} compiled since launch", if fresh == 1 { "" } else { "s" });
    global_always(l.as_str());
    t.lifted_at = 0;
}

/// The period's line: pipelines built on the frame, their milliseconds and the
/// slowest, the material ones among them, and those under the loading hold; a window run its length is
/// closed first. Starts the next period.
pub(crate) fn pipeline_period(b: &mut Backend, out: &mut dyn Write) {
    let window = in_window(&b.dev.tally);
    let t = &mut b.dev.tally;
    if t.lifted_at != 0 && !window {
        close_window(t);
    }
    let _ = write!(
        out,
        "[vkpipe] {} pipeline{} built on the frame in {:.2} ms (worst {:.2} ms), {} of them a material's; {} under the loading hold",
        t.frame,
        plural(t.frame),
        t.frame_ms,
        t.worst_ms,
        t.material,
        t.held
    );
    t.frame = 0;
    t.material = 0;
    t.held = 0;
    t.frame_ms = 0.0;
    t.worst_ms = 0.0;
}

// ---- the device self-check ----

const TALLY_SMALL: i64 = 256;
const TALLY_INLINE: i64 = 4096;
const TALLY_STAGED: i64 = 98304;
const CHECK: &str = "VkBackend.TallyDeviceCheck";

/// Each failure is logged as "{prefix} FAIL: {what}" and the first goes to `out`.
struct Checker<'o, 'b> {
    ok: bool,
    out: &'o mut TextOut<'b>,
}

impl Checker<'_, '_> {
    fn expect(&mut self, cond: bool, what: core::fmt::Arguments<'_>) {
        if cond {
            return;
        }
        let mut l = LineBuf::new();
        let _ = write!(l, "{CHECK} FAIL: {what}");
        global_info(l.as_str());
        if self.ok {
            let _ = self.out.write_fmt(what);
        }
        self.ok = false;
    }
}

/// A hand-built command list of `UpdateBuffer` records: the `i64` opcode
/// word, the header, then the bytes padded to 8. Held as words so the base is 8-aligned.
#[derive(Default)]
struct Stream {
    words: Vec<u64>,
}

impl Stream {
    fn update(&mut self, buffer: BufferId, offset: i64, bytes: i64) {
        self.words.push(Op::UpdateBuffer as u64);
        let head = UpdateBufferCmd { buffer, _pad: [0; 4], offset, bytes: bytes as i32, _pad1: [0; 4] };
        for w in bytemuck::bytes_of(&head).chunks_exact(8) {
            self.words.push(bytemuck::pod_read_unaligned::<u64>(w));
        }
        let pad_words = (bytes as usize).div_ceil(8);
        self.words.resize(self.words.len() + pad_words, 0);
    }

    fn bytes(&self) -> &[u8] {
        bytemuck::cast_slice(&self.words)
    }
}

/// Upload labels, names and totals of one take.
struct Uploads {
    top: [NamedEntry; 4],
    n: usize,
    names: [u8; 128],
    totals: UploadTotals,
}

impl Uploads {
    fn take(b: &mut Backend) -> Self {
        let mut u = Self {
            top: [NamedEntry::default(); 4],
            n: 0,
            names: [0; 128],
            totals: UploadTotals::default(),
        };
        u.n = timing::take_uploads(b, &mut u.top, &mut u.names, &mut u.totals);
        u
    }

    fn is(&self, i: usize, name: &str, bytes: f64, count: i64) -> bool {
        let Some(e) = self.top[..self.n].get(i) else {
            return false;
        };
        let s = e.name_off as usize;
        self.names.get(s..s + e.name_len as usize) == Some(name.as_bytes()) && e.value == bytes && e.count == count
    }
}

impl core::fmt::Display for Uploads {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for (i, e) in self.top[..self.n].iter().enumerate() {
            let s = e.name_off as usize;
            let name = self.names.get(s..s + e.name_len as usize).and_then(|n| core::str::from_utf8(n).ok()).unwrap_or("?");
            let sep = if i == 0 { "" } else { ", " };
            write!(f, "{sep}UploadTop {{ Label = {name}, Bytes = {}, Updates = {} }}", e.value, e.count)?;
        }
        Ok(())
    }
}

fn submit(sh: &Shared, b: &mut Backend, s: &Stream) -> bool {
    crate::execute::record::submit(sh, b, s.bytes(), "vk tally check", &[], SubmitFlags::empty()).is_ok()
}

fn small_list(s: &mut Stream, s1: BufferId) {
    s.words.clear();
    s.update(s1, 0, TALLY_SMALL);
}

/// The device tally check: frame one updates two small buffers and a big one twice
/// (inline then staged, so 102,912 bytes), frame two 256 more; after the take one 256-byte frame alone, then
/// the same list with the frame untimed, which the totals hold and the per-op table does not. The first
/// failure goes to `out`; true on pass.
pub(crate) fn check(sh: &Shared, b: &mut Backend, out: &mut TextOut<'_>) -> Outcome<bool> {
    let had_time_ops = b.dev.timing.time_ops;
    timing::set_time_ops(b, true);
    let mut c = Checker { ok: true, out };
    let mut ops = [OpCostFfi::default(); OP_COUNT];
    let _ = Uploads::take(b);
    let _ = timing::take_ops(b, &mut ops);
    let _ = timing::take_translate(b);

    let make = |sh: &Shared, b: &mut Backend, bytes: i64, label: &str| {
        let desc = BufferDescFfi { bytes, usage: BufferUse::STORAGE.bits(), memory: MemoryKind::Device as u8, _pad: [0; 6] };
        crate::resources::buffers::create(sh, b, &desc, label, false).unwrap_or(BufferId::NULL)
    };
    let s1 = make(sh, b, TALLY_SMALL, "tally check small");
    let s2 = make(sh, b, TALLY_SMALL, "tally check small");
    let big = make(sh, b, TALLY_INLINE + TALLY_STAGED, "tally check big");
    let made = !s1.is_null() && !s2.is_null() && !big.is_null();
    c.expect(made, format_args!("the check's three buffers exist"));
    if made {
        let mut s = Stream::default();
        s.update(s1, 0, TALLY_SMALL);
        s.update(s2, 0, TALLY_SMALL);
        s.update(big, 0, TALLY_INLINE);
        s.update(big, TALLY_INLINE, TALLY_STAGED);
        timing::set_time_frame(b, true);
        c.expect(submit(sh, b, &s), format_args!("the first frame's list submits"));
        timing::frame_timed(sh, b)?;
        small_list(&mut s, s1);
        timing::set_time_frame(b, true);
        c.expect(submit(sh, b, &s), format_args!("the second frame's list submits"));
        timing::frame_timed(sh, b)?;

        let up = Uploads::take(b);
        let (_, _, peak_ms) = timing::take_ops(b, &mut ops);
        let whole = timing::take_translate(b).ms;
        let parts: f64 = ops.iter().map(|o| o.ms).sum();
        let upd = ops[Op::UpdateBuffer as usize];
        let draws = ops[Op::Draw as usize].n;
        let (inl, st, peak) = (up.totals.inlined, up.totals.staged, up.totals.peak);
        c.expect(
            inl == 4864 && st == 98304 && peak == 102912,
            format_args!("256 + 256 + 4,096 + 256 bytes go inline and 98,304 through staging, the first frame's 102,912 the worst (got {inl}, {st}, {peak})"),
        );
        c.expect(
            up.n == 2 && up.is(0, "tally check big", 102400.0, 2) && up.is(1, "tally check small", 768.0, 3),
            format_args!("the big buffer leads with 102,400 bytes over two updates, then the two small ones under one label with 768 over three (got {up})"),
        );
        c.expect(
            upd.n == 5 && upd.ms > 0.0 && draws == 0,
            format_args!("the five updates are the UpdateBuffer op's and took time; no draw is counted (got {} in {:.4} ms, {draws} draws)", upd.n, upd.ms),
        );
        c.expect(
            parts <= whole + 1e-9 && peak_ms > 0.0 && peak_ms < whole,
            format_args!("the ops' times are parts of the translation's, and one frame's is some of it, not all ({parts:.4} and {peak_ms:.4} of {whole:.4} ms)"),
        );

        small_list(&mut s, s1);
        timing::set_time_frame(b, true);
        c.expect(submit(sh, b, &s), format_args!("the list after the take submits"));
        timing::frame_timed(sh, b)?;
        let up = Uploads::take(b);
        let (_, _, peak_ms) = timing::take_ops(b, &mut ops);
        let _ = timing::take_translate(b);
        let (inl, st, peak) = (up.totals.inlined, up.totals.staged, up.totals.peak);
        let upd_n = ops[Op::UpdateBuffer as usize].n;
        c.expect(
            inl == 256 && st == 0 && peak == 256 && peak_ms > 0.0 && up.n == 1 && up.is(0, "tally check small", 256.0, 1) && upd_n == 1,
            format_args!("a take starts the next period from zero: one 256-byte update is all it holds, its frame the worst (got {inl}, {st}, {peak}, {peak_ms:.4} ms, {up}, {upd_n} ops)"),
        );

        small_list(&mut s, s1);
        c.expect(submit(sh, b, &s), format_args!("the untimed list submits"));
        timing::frame_timed(sh, b)?;
        let up = Uploads::take(b);
        let _ = timing::take_ops(b, &mut ops);
        let tr = timing::take_translate(b);
        let (whole, lists, inl) = (tr.ms, tr.lists, up.totals.inlined);
        let upd_n = ops[Op::UpdateBuffer as usize].n;
        c.expect(
            upd_n == 0 && whole > 0.0 && lists == 1 && inl == 256 && up.n == 1 && up.is(0, "tally check small", 256.0, 1),
            format_args!("a list outside a timed frame is counted and timed whole, with no per-op clock read: no ops, one list of 256 bytes in {whole:.4} ms (got {upd_n} ops, {lists} list(s), {inl} bytes, {up})"),
        );
        let _ = timing::take_gpu(sh, b);
        let _ = timing::take_passes(b, &mut [], &mut []);
    }
    for id in [s1, s2, big] {
        if !id.is_null() {
            let _ = crate::resources::buffers::destroy(sh, b, id);
        }
    }
    timing::set_time_ops(b, had_time_ops);
    let ok = c.ok;
    global_info(if ok { "VkBackend.TallyDeviceCheck: passed" } else { "VkBackend.TallyDeviceCheck: FAILED -- see above" });
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_line_lists_every_feature() {
        let mut t = Tally::new();
        t.feat_held[0] = 3;
        t.feat_frame[3] = 1;
        let mut s = String::new();
        write_feature_line(&t, &mut s);
        assert_eq!(
            s,
            "[vkpipe] by feature, from the hold to 10 s after it: grass 3 under the hold, 0 on the frame; \
             particles 0 under the hold, 0 on the frame; environment probe 0 under the hold, 0 on the frame; \
             CX windows 0 under the hold, 1 on the frame"
        );
    }

    #[test]
    fn update_records_are_word_aligned() {
        let mut s = Stream::default();
        s.update(BufferId(7), 16, 12);
        // Opcode word, a 24-byte header, then 12 bytes padded to 16.
        assert_eq!(s.words.len(), 1 + 3 + 2);
        assert_eq!(s.words[0], 15);
        let head: UpdateBufferCmd = bytemuck::pod_read_unaligned(&s.bytes()[8..32]);
        assert_eq!((head.buffer, head.offset, head.bytes), (BufferId(7), 16, 12));
    }
}
