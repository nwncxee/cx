//! GPU and CPU timing: timestamp queries around each graphics slot and its
//! top-level passes, wait and translate times, submit phase ticks, upload totals and per-op cost. Every
//! "take" resets what it read.
//!
//! Hot path: the hooks `execute` calls while recording ([`time_begin`], [`pass_begin`], [`note_op`], ...) allocate
//! nothing once each pass label and upload label has been seen; the takes sort and copy into caller buffers
//! and keep every vector's capacity.

use alloc::string::String;
use alloc::vec::Vec;
use ash::vk;

use cx_core::graphics::vk::backend::{
    vk_fnv1a_64_trim_nul, vk_pass_ts_begin, vk_pass_ts_close_pending, vk_pass_ts_end, vk_ticks_to_ms,
    vk_timestamp_delta_ms, vk_update_frame_peaks, FramePeakState, PassTsState, MAX_PASS_PAIRS, MAX_TIMING_SLOTS,
    PASS_QUERIES_PER_SLOT,
};
use cx_host::platform::clock::tick_frequency;
use cx_host::runtime::tracy;

use crate::backend::{fx_map, Backend, FxMap, Shared};
use crate::error::Outcome;
use crate::types::{NamedEntry, OpCostFfi, SubmitPhaseTicks, TranslateMs, UploadTotals, WaitMs, OP_COUNT};

/// Slots timed per lane; a slot past it records untimed.
pub const SLOTS: usize = MAX_TIMING_SLOTS as usize;
const PAIRS: usize = MAX_PASS_PAIRS as usize;
const PER_SLOT: u32 = PASS_QUERIES_PER_SLOT as u32;
/// Tracy's GPU context id for the graphics queue.
const TRACY_GPU_CTX_GRAPHICS: u8 = 1;
/// The label a pass with an empty name is banked under.
const UNNAMED: &[u8] = b"unnamed";

/// Interned names: an index per distinct name, found by FNV hash then compared, so a lookup allocates
/// nothing and a new name allocates once.
struct Names {
    text: Vec<String>,
    by_hash: FxMap<u64, u32>,
}

impl Names {
    const fn new() -> Self {
        Self { text: Vec::new(), by_hash: fx_map() }
    }

    /// `name`'s index (NULs trimmed; empty is [`UNNAMED`]).
    fn intern(&mut self, name: &[u8]) -> u32 {
        let r = vk_fnv1a_64_trim_nul(name);
        let (hash, bytes) = if r.trimmed_len == 0 {
            (vk_fnv1a_64_trim_nul(UNNAMED).hash, UNNAMED)
        } else {
            (r.hash, &name[..r.trimmed_len])
        };
        if let Some(&i) = self.by_hash.get(&hash) {
            if self.text[i as usize].as_bytes() == bytes {
                return i;
            }
            // A hash collision: find it by text, rare enough to scan.
            if let Some(j) = self.text.iter().position(|t| t.as_bytes() == bytes) {
                return j as u32;
            }
        }
        let i = self.text.len() as u32;
        self.text.push(String::from_utf8_lossy(bytes).into_owned());
        self.by_hash.entry(hash).or_insert(i);
        i
    }

    fn get(&self, i: u32) -> &str {
        self.text.get(i as usize).map_or("", String::as_str)
    }
}

/// Per-name sums since the last take, with the indices touched so a take visits only those.
struct Sums {
    value: Vec<f64>,
    count: Vec<i64>,
    touched: Vec<u32>,
}

impl Sums {
    const fn new() -> Self {
        Self { value: Vec::new(), count: Vec::new(), touched: Vec::new() }
    }

    fn add(&mut self, i: u32, value: f64, count: i64) {
        let at = i as usize;
        if at >= self.value.len() {
            self.value.resize(at + 1, 0.0);
            self.count.resize(at + 1, 0);
        }
        if self.count[at] == 0 && !self.touched.contains(&i) {
            self.touched.push(i);
        }
        self.value[at] += value;
        self.count[at] += count;
    }

    /// Writes the touched sums, largest value first, into `out` with names packed into `names`; an entry
    /// whose name does not fit is dropped. Zeroes what it read.
    fn take(&mut self, n: &Names, out: &mut [NamedEntry], names: &mut [u8]) -> usize {
        let value = &self.value;
        self.touched.sort_unstable_by(|a, b| value[*b as usize].total_cmp(&value[*a as usize]));
        let mut w = 0;
        let mut off = 0usize;
        for &i in &self.touched {
            if w == out.len() {
                break;
            }
            let s = n.get(i).as_bytes();
            let Some(end) = off.checked_add(s.len()).filter(|&e| e <= names.len()) else {
                continue;
            };
            names[off..end].copy_from_slice(s);
            out[w] = NamedEntry {
                name_off: off as u32,
                name_len: s.len() as u32,
                value: self.value[i as usize],
                count: self.count[i as usize],
            };
            off = end;
            w += 1;
        }
        for &i in &self.touched {
            self.value[i as usize] = 0.0;
            self.count[i as usize] = 0;
        }
        self.touched.clear();
        w
    }
}

/// One slot's pass timestamp pairs.
#[derive(Clone, Copy)]
struct PassSlot {
    /// The interned label of each pair.
    names: [u32; PAIRS],
    count: i32,
    tracy_gen: u32,
    tracy_pairs: i32,
}

impl PassSlot {
    const EMPTY: Self = Self { names: [0; PAIRS], count: 0, tracy_gen: 0, tracy_pairs: 0 };
}

/// Timing state.
pub struct Timing {
    time_pool: vk::QueryPool,
    pass_pool: vk::QueryPool,
    tick_ns: f64,
    /// Slot `i`'s last submit carried a timestamp pair.
    slot_timed: [bool; SLOTS],
    pass_slots: [PassSlot; SLOTS],
    pass_slot: usize,
    pass_depth: i32,
    pass_active: bool,
    pass_timing: bool,
    tracy_was_conn: bool,
    tracy_gen: u32,
    labels: Names,
    pass_ms: Sums,
    /// Time every graphics submit while set; cleared by [`frame_timed`].
    pub(crate) time_frame: bool,
    /// Read a CPU clock per recorded command while `time_frame` is set.
    pub(crate) time_ops: bool,
    /// The recording being made is timed (latched from `time_frame` at slot begin).
    pub(crate) timing: bool,
    ops_timed: bool,
    gpu_ms_sum: f64,
    gpu_frames: i32,
    op_frames: i32,
    /// Milliseconds blocked on the timeline, the acquire and the low-latency sleep since the last take.
    pub(crate) wait: WaitMs,
    translate_ticks: i64,
    sets: i32,
    sets_made: i32,
    sets_retired: i32,
    draws: i32,
    lists: i32,
    barriers: i32,
    op_ticks: [i64; OP_COUNT],
    op_n: [i32; OP_COUNT],
    inline_bytes: i64,
    staged_bytes: i64,
    peak: FramePeakState,
    up_labels: Names,
    uploads: Sums,
    /// Phase ticks of the last graphics submit or hold.
    pub(crate) phases: SubmitPhaseTicks,
    pub(crate) last_submit_ticks: i64,
}

impl Timing {
    /// Nothing measured.
    pub fn new() -> Self {
        Self {
            time_pool: vk::QueryPool::null(),
            pass_pool: vk::QueryPool::null(),
            tick_ns: 0.0,
            slot_timed: [false; SLOTS],
            pass_slots: [PassSlot::EMPTY; SLOTS],
            pass_slot: 0,
            pass_depth: 0,
            pass_active: false,
            pass_timing: false,
            tracy_was_conn: false,
            tracy_gen: 0,
            labels: Names::new(),
            pass_ms: Sums::new(),
            time_frame: false,
            time_ops: false,
            timing: false,
            ops_timed: false,
            gpu_ms_sum: 0.0,
            gpu_frames: 0,
            op_frames: 0,
            wait: WaitMs { gpu: 0.0, acquire: 0.0, sleep: 0.0 },
            translate_ticks: 0,
            sets: 0,
            sets_made: 0,
            sets_retired: 0,
            draws: 0,
            lists: 0,
            barriers: 0,
            op_ticks: [0; OP_COUNT],
            op_n: [0; OP_COUNT],
            inline_bytes: 0,
            staged_bytes: 0,
            peak: FramePeakState { frame_bytes_mark: 0, frame_ticks_mark: 0, peak_bytes: 0, peak_ticks: 0 },
            up_labels: Names::new(),
            uploads: Sums::new(),
            phases: SubmitPhaseTicks {
                submit_held: 0,
                slot: 0,
                swap_opt: 0,
                flush: 0,
                begin_other: 0,
                body: 0,
                trim: 0,
                finish: 0,
            },
            last_submit_ticks: 0,
        }
    }
}

impl Default for Timing {
    fn default() -> Self {
        Self::new()
    }
}

// ---- open / close ----

/// Makes the timestamp pools: none when the device cannot time graphics and compute or
/// reports no tick period; the pass pool is optional on top of the slot pool.
pub(crate) fn open_timing(sh: &Shared, b: &mut Backend) {
    let limits = &sh.gpu.props.limits;
    if limits.timestamp_compute_and_graphics == vk::FALSE || !(limits.timestamp_period > 0.0) {
        return;
    }
    let t = &mut b.dev.timing;
    let ci = vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::TIMESTAMP).query_count(SLOTS as u32 * 2);
    // SAFETY: `ci` is a valid create info; the pool is destroyed in `close_timing`.
    let Ok(pool) = (unsafe { sh.gpu.device.create_query_pool(&ci, None) }) else {
        return;
    };
    t.time_pool = pool;
    t.tick_ns = f64::from(limits.timestamp_period);
    let pci = vk::QueryPoolCreateInfo::default()
        .query_type(vk::QueryType::TIMESTAMP)
        .query_count(SLOTS as u32 * PER_SLOT);
    // SAFETY: as above.
    if let Ok(p) = unsafe { sh.gpu.device.create_query_pool(&pci, None) } {
        t.pass_pool = p;
    }
}

/// Destroys the timestamp pools; the device is idle.
pub(crate) fn close_timing(sh: &Shared, b: &mut Backend) {
    let t = &mut b.dev.timing;
    for pool in [&mut t.time_pool, &mut t.pass_pool] {
        if *pool != vk::QueryPool::null() {
            // SAFETY: the pool was made on this device and no submit using it is pending (close waited idle).
            unsafe { sh.gpu.device.destroy_query_pool(*pool, None) };
            *pool = vk::QueryPool::null();
        }
    }
    t.slot_timed = [false; SLOTS];
}

// ---- recording hooks (`execute`) ----

/// At graphics slot `slot`'s begin, its last submit has finished: banks the pair it wrote and its pass
/// pairs, then opens a new pair when this recording is timed. `cmd` is recording.
pub(crate) fn time_begin(sh: &Shared, b: &mut Backend, slot: usize, cmd: vk::CommandBuffer) {
    let dev = &sh.gpu.device;
    let t = &mut b.dev.timing;
    // The latch says "this recording is timed", which the per-op table reads; a device that cannot write
    // timestamps still times the CPU side, so it is set before the pool is consulted.
    t.timing = t.time_frame;
    t.pass_timing = false;
    if slot >= SLOTS {
        return;
    }
    if t.time_pool == vk::QueryPool::null() {
        t.pass_slots[slot].count = 0;
        return;
    }
    let first = slot as u32 * 2;
    if t.slot_timed[slot] {
        let tracy_on = tracy::is_connected();
        if !tracy_on {
            t.tracy_was_conn = false;
        }
        let mut ts = [0u64; 2];
        // SAFETY: the two queries were reset and written by this slot's last submit, which has finished; no
        // wait flag, so an unavailable result returns NOT_READY and is skipped.
        let read = unsafe { dev.get_query_pool_results(t.time_pool, first, &mut ts[..], vk::QueryResultFlags::TYPE_64) };
        if read.is_ok() {
            let gpu_ms = vk_timestamp_delta_ms(ts[0], ts[1], t.tick_ns);
            t.gpu_ms_sum += gpu_ms;
            if tracy_on {
                if !t.tracy_was_conn {
                    t.tracy_gen = t.tracy_gen.wrapping_add(1);
                    tracy::gpu_new_context(TRACY_GPU_CTX_GRAPHICS, ts[0] as i64, t.tick_ns as f32, b"Alloy Graphics");
                    t.tracy_was_conn = true;
                }
                // SAFETY: a static NUL-terminated name.
                unsafe { tracy::plot(b"Alloy GPU ms\0".as_ptr(), gpu_ms) };
            }
        }
        let ps = t.pass_slots[slot];
        let pairs = ps.count.clamp(0, MAX_PASS_PAIRS) as usize;
        if pairs > 0 && t.pass_pool != vk::QueryPool::null() {
            let mut pt = [0u64; PER_SLOT as usize];
            let base = slot as u32 * PER_SLOT;
            // SAFETY: as above, for the slot's first `pairs * 2` pass queries, all written by its last submit.
            let read = unsafe {
                dev.get_query_pool_results(t.pass_pool, base, &mut pt[..pairs * 2], vk::QueryResultFlags::TYPE_64)
            };
            if read.is_ok() {
                let send = tracy_on && t.tracy_was_conn && ps.tracy_gen == t.tracy_gen && ps.tracy_pairs > 0;
                let tracy_n = if send { pairs.min(ps.tracy_pairs as usize) } else { 0 };
                for i in 0..pairs {
                    let (bg, en) = (pt[i * 2], pt[i * 2 + 1]);
                    if en < bg {
                        continue;
                    }
                    t.pass_ms.add(ps.names[i], vk_timestamp_delta_ms(bg, en, t.tick_ns), 1);
                    if i < tracy_n {
                        let q0 = (base + i as u32 * 2) as u16;
                        tracy::gpu_time(TRACY_GPU_CTX_GRAPHICS, q0, bg as i64);
                        tracy::gpu_time(TRACY_GPU_CTX_GRAPHICS, q0 + 1, en as i64);
                    }
                }
            }
        }
        t.slot_timed[slot] = false;
    }
    let ps = &mut t.pass_slots[slot];
    ps.count = 0;
    ps.tracy_pairs = 0;
    ps.tracy_gen = 0;
    t.pass_depth = 0;
    t.pass_active = false;
    if !t.timing {
        return;
    }
    // SAFETY: `cmd` is recording outside a render pass (slot begin); the queries are this slot's own.
    unsafe {
        dev.cmd_reset_query_pool(cmd, t.time_pool, first, 2);
        dev.cmd_write_timestamp(cmd, vk::PipelineStageFlags::TOP_OF_PIPE, t.time_pool, first);
    }
    if t.pass_pool != vk::QueryPool::null() {
        // SAFETY: as above, the slot's own pass range.
        unsafe { dev.cmd_reset_query_pool(cmd, t.pass_pool, slot as u32 * PER_SLOT, PER_SLOT) };
        t.pass_slot = slot;
        t.pass_timing = true;
    }
}

/// At graphics slot `slot`'s end: closes the pair when timed; `ok` false (the recording was
/// abandoned) drops its pass pairs.
pub(crate) fn time_end(sh: &Shared, b: &mut Backend, slot: usize, cmd: vk::CommandBuffer, ok: bool) {
    let t = &mut b.dev.timing;
    if slot >= SLOTS {
        return;
    }
    if !ok {
        t.pass_slots[slot].count = 0;
    }
    t.pass_timing = false;
    if t.time_pool == vk::QueryPool::null() || !t.timing {
        return;
    }
    // SAFETY: `cmd` is recording; the query is the slot's end query, reset at its begin.
    unsafe { sh.gpu.device.cmd_write_timestamp(cmd, vk::PipelineStageFlags::BOTTOM_OF_PIPE, t.time_pool, slot as u32 * 2 + 1) };
    t.slot_timed[slot] = ok;
}

/// The submit carrying slot `slot`'s recording failed: its queries were never written, so the next begin
/// must not read them (a slot left timed would read a reset that never executed).
pub(crate) fn submit_failed(b: &mut Backend, slot: usize) {
    if slot < SLOTS {
        let t = &mut b.dev.timing;
        t.slot_timed[slot] = false;
        t.pass_slots[slot].count = 0;
    }
}

fn pass_state(t: &Timing) -> PassTsState {
    PassTsState {
        pair_count: t.pass_slots[t.pass_slot].count,
        depth: t.pass_depth,
        active: u8::from(t.pass_active),
        _pad: [0; 3],
    }
}

fn store_pass_state(t: &mut Timing, st: &PassTsState) {
    t.pass_slots[t.pass_slot].count = st.pair_count;
    t.pass_depth = st.depth;
    t.pass_active = st.active != 0;
}

/// A label opened: an outermost one while timing writes a begin timestamp and
/// banks under `name`.
pub(crate) fn pass_begin(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer, name: &[u8]) {
    let t = &mut b.dev.timing;
    let mut st = pass_state(t);
    let act = vk_pass_ts_begin(t.pass_slot as i32, t.pass_timing, &mut st);
    if act.emit != 0 {
        // SAFETY: `cmd` is recording; `query_index` is inside this slot's range, reset at its begin.
        unsafe { sh.gpu.device.cmd_write_timestamp(cmd, vk::PipelineStageFlags::TOP_OF_PIPE, t.pass_pool, act.query_index) };
        let label = t.labels.intern(name);
        let (generation, conn) = (t.tracy_gen, t.tracy_was_conn);
        let ps = &mut t.pass_slots[t.pass_slot];
        ps.names[ps.count as usize] = label;
        if conn {
            if ps.count == 0 {
                ps.tracy_gen = generation;
                ps.tracy_pairs = 0;
            }
            if ps.tracy_gen == generation {
                tracy::gpu_zone_begin(TRACY_GPU_CTX_GRAPHICS, act.query_index as u16, name);
            }
        }
    }
    store_pass_state(t, &st);
}

fn pass_close(sh: &Shared, t: &mut Timing, cmd: vk::CommandBuffer, emit: bool, query: u32) {
    if !emit {
        return;
    }
    // SAFETY: `cmd` is recording; `query` is inside this slot's range, reset at its begin.
    unsafe { sh.gpu.device.cmd_write_timestamp(cmd, vk::PipelineStageFlags::BOTTOM_OF_PIPE, t.pass_pool, query) };
    let (generation, conn) = (t.tracy_gen, t.tracy_was_conn);
    let ps = &mut t.pass_slots[t.pass_slot];
    if conn && ps.tracy_gen == generation {
        tracy::gpu_zone_end(TRACY_GPU_CTX_GRAPHICS, query as u16);
        ps.tracy_pairs += 1;
    }
}

/// A label closed.
pub(crate) fn pass_end(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer) {
    let t = &mut b.dev.timing;
    let mut st = pass_state(t);
    let act = vk_pass_ts_end(t.pass_slot as i32, &mut st);
    pass_close(sh, t, cmd, act.emit != 0, act.query_index);
    store_pass_state(t, &st);
}

/// The recording ends with labels open.
pub(crate) fn pass_close_pending(sh: &Shared, b: &mut Backend, cmd: vk::CommandBuffer) {
    let t = &mut b.dev.timing;
    let mut st = pass_state(t);
    let act = vk_pass_ts_close_pending(t.pass_slot as i32, &mut st);
    pass_close(sh, t, cmd, act.emit != 0, act.query_index);
    store_pass_state(t, &st);
}

/// Does the recording read a CPU clock per command (timed frame and `time_ops`)?
pub(crate) fn ops_timed(b: &Backend) -> bool {
    b.dev.timing.timing && b.dev.timing.time_ops
}

/// One command's translation ticks under [`ops_timed`].
pub(crate) fn note_op(b: &mut Backend, op: usize, ticks: i64) {
    let t = &mut b.dev.timing;
    if op < OP_COUNT {
        t.op_ticks[op] = t.op_ticks[op].saturating_add(ticks);
        t.op_n[op] = t.op_n[op].saturating_add(1);
        t.ops_timed = true;
    }
}

/// One list translated: its ticks and the bind sets (written, newly made) and draws it carried.
pub(crate) fn note_translate(b: &mut Backend, ticks: i64, sets: i32, made: i32, draws: i32) {
    let t = &mut b.dev.timing;
    t.translate_ticks = t.translate_ticks.saturating_add(ticks);
    t.sets = t.sets.saturating_add(sets);
    t.sets_made = t.sets_made.saturating_add(made);
    t.draws = t.draws.saturating_add(draws);
    t.lists = t.lists.saturating_add(1);
}

/// One barrier call recorded.
pub(crate) fn note_barrier(b: &mut Backend) {
    b.dev.timing.barriers = b.dev.timing.barriers.saturating_add(1);
}

/// Descriptor pools the set pool retired since the last note, for the period line.
pub(crate) fn note_sets_retired(b: &mut Backend, retired: u32) {
    let n = i32::try_from(retired).unwrap_or(i32::MAX);
    b.dev.timing.sets_retired = b.dev.timing.sets_retired.saturating_add(n);
}

/// One buffer update of `bytes` into the buffer labelled `label`, inline or through staging.
pub(crate) fn note_upload(b: &mut Backend, label: &str, bytes: i64, staged: bool) {
    let t = &mut b.dev.timing;
    if staged {
        t.staged_bytes = t.staged_bytes.saturating_add(bytes);
    } else {
        t.inline_bytes = t.inline_bytes.saturating_add(bytes);
    }
    let i = t.up_labels.intern(label.as_bytes());
    t.uploads.add(i, bytes as f64, 1);
}

/// Milliseconds blocked on the swapchain acquire.
pub(crate) fn note_acquire_wait(b: &mut Backend, ms: f64) {
    b.dev.timing.wait.acquire += ms;
}

/// Milliseconds slept for low latency.
pub(crate) fn note_sleep(b: &mut Backend, ms: f64) {
    b.dev.timing.wait.sleep += ms;
}

/// The last graphics submit's phase ticks and its whole CPU ticks.
pub(crate) fn note_submit(b: &mut Backend, phases: SubmitPhaseTicks, ticks: i64) {
    b.dev.timing.phases = phases;
    b.dev.timing.last_submit_ticks = ticks;
}

/// Whether graphics submits are being timed.
pub(crate) fn time_frame(b: &Backend) -> bool {
    b.dev.timing.time_frame
}

/// Sets `time_frame`: time the graphics submits until [`frame_timed`].
pub(crate) fn set_time_frame(b: &mut Backend, on: bool) {
    b.dev.timing.time_frame = on;
}

/// Is `time_ops` set?
pub(crate) fn time_ops(b: &Backend) -> bool {
    b.dev.timing.time_ops
}

/// Sets `time_ops`.
pub(crate) fn set_time_ops(b: &mut Backend, on: bool) {
    b.dev.timing.time_ops = on;
}

// ---- takes ----

/// Wait times since the last take.
pub(crate) fn take_wait(b: &mut Backend) -> WaitMs {
    core::mem::replace(&mut b.dev.timing.wait, WaitMs { gpu: 0.0, acquire: 0.0, sleep: 0.0 })
}

/// Translate time since the last take, with the sets, draws, lists and barriers it carried.
pub(crate) fn take_translate(b: &mut Backend) -> TranslateMs {
    let t = &mut b.dev.timing;
    let r = TranslateMs {
        ms: vk_ticks_to_ms(t.translate_ticks, tick_frequency()),
        sets: t.sets,
        made: t.sets_made,
        retired: t.sets_retired,
        draws: t.draws,
        lists: t.lists,
        barriers: t.barriers,
    };
    t.translate_ticks = 0;
    t.peak.frame_ticks_mark = 0;
    t.sets = 0;
    t.sets_made = 0;
    t.sets_retired = 0;
    t.draws = 0;
    t.lists = 0;
    t.barriers = 0;
    r
}

/// The frame's submits are all made: counts it, banks it against the period's worst, and
/// times nothing after it.
pub(crate) fn frame_timed(_sh: &Shared, b: &mut Backend) -> Outcome<()> {
    let t = &mut b.dev.timing;
    t.gpu_frames = t.gpu_frames.saturating_add(1);
    if t.ops_timed {
        t.op_frames = t.op_frames.saturating_add(1);
        t.ops_timed = false;
    }
    t.time_frame = false;
    vk_update_frame_peaks(t.inline_bytes, t.staged_bytes, t.translate_ticks, &mut t.peak);
    Ok(())
}

/// The GPU time banked since the last take per timed frame, and how many frames (0 ms when none).
pub(crate) fn take_gpu(_sh: &Shared, b: &mut Backend) -> (f64, i32) {
    let t = &mut b.dev.timing;
    let n = t.gpu_frames;
    let avg = if n == 0 { 0.0 } else { t.gpu_ms_sum / f64::from(n) };
    t.gpu_ms_sum = 0.0;
    t.gpu_frames = 0;
    (avg, n)
}

/// Per-pass GPU ms since the last take, costliest first, into `out` with names packed into `names` (see
/// [`NamedEntry`]; `count` is the samples banked); returns entries written. Entries whose name does not
/// fit are dropped.
pub(crate) fn take_passes(b: &mut Backend, out: &mut [NamedEntry], names: &mut [u8]) -> usize {
    let t = &mut b.dev.timing;
    t.pass_ms.take(&t.labels, out, names)
}

/// Upload labels since the last take, the most bytes first (`value` bytes, `count` updates), and the inline,
/// staged and worst-frame totals, as [`take_passes`].
pub(crate) fn take_uploads(b: &mut Backend, out: &mut [NamedEntry], names: &mut [u8], totals: &mut UploadTotals) -> usize {
    let t = &mut b.dev.timing;
    *totals = UploadTotals { inlined: t.inline_bytes, staged: t.staged_bytes, peak: t.peak.peak_bytes };
    t.inline_bytes = 0;
    t.staged_bytes = 0;
    t.peak.peak_bytes = 0;
    t.peak.frame_bytes_mark = 0;
    t.uploads.take(&t.up_labels, out, names)
}

/// Per-op translation since the last take into `out` (indexed by op, `OP_COUNT` at most); returns
/// (written, frames whose per-op clocks were read, the worst timed frame's translate ms).
pub(crate) fn take_ops(b: &mut Backend, out: &mut [OpCostFfi]) -> (usize, i32, f64) {
    let t = &mut b.dev.timing;
    let freq = tick_frequency();
    let n = out.len().min(OP_COUNT);
    for (i, o) in out[..n].iter_mut().enumerate() {
        *o = OpCostFfi { op: i as u8, _pad: [0; 3], n: t.op_n[i], ms: vk_ticks_to_ms(t.op_ticks[i], freq) };
    }
    let r = (n, t.op_frames, vk_ticks_to_ms(t.peak.peak_ticks, freq));
    t.op_ticks = [0; OP_COUNT];
    t.op_n = [0; OP_COUNT];
    t.op_frames = 0;
    t.peak.peak_ticks = 0;
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_name<'a>(e: &NamedEntry, names: &'a [u8]) -> &'a str {
        core::str::from_utf8(&names[e.name_off as usize..(e.name_off + e.name_len) as usize]).unwrap()
    }

    #[test]
    fn names_intern_once_and_trim() {
        let mut n = Names::new();
        let a = n.intern(b"shadow\0\0");
        assert_eq!(n.intern(b"shadow"), a);
        let e = n.intern(b"");
        assert_eq!(n.get(e), "unnamed");
        assert_ne!(n.intern(b"gbuffer"), a);
        assert_eq!(n.text.len(), 3);
    }

    #[test]
    fn sums_take_sorted_and_reset() {
        let mut n = Names::new();
        let mut s = Sums::new();
        let small = n.intern(b"tally check small");
        let big = n.intern(b"tally check big");
        for _ in 0..3 {
            s.add(small, 256.0, 1);
        }
        s.add(big, 4096.0, 1);
        s.add(big, 98304.0, 1);
        let mut out = [NamedEntry { name_off: 0, name_len: 0, value: 0.0, count: 0 }; 4];
        let mut names = [0u8; 64];
        let w = s.take(&n, &mut out, &mut names);
        assert_eq!(w, 2);
        assert_eq!(entry_name(&out[0], &names), "tally check big");
        assert_eq!((out[0].value, out[0].count), (102400.0, 2));
        assert_eq!(entry_name(&out[1], &names), "tally check small");
        assert_eq!((out[1].value, out[1].count), (768.0, 3));
        assert_eq!(s.take(&n, &mut out, &mut names), 0);
        s.add(small, 256.0, 1);
        assert_eq!(s.take(&n, &mut out, &mut names), 1);
        assert_eq!((out[0].value, out[0].count), (256.0, 1));
    }

    #[test]
    fn sums_drop_names_that_do_not_fit() {
        let mut n = Names::new();
        let mut s = Sums::new();
        let long = n.intern(b"a name far too long for the buffer");
        let short = n.intern(b"ok");
        s.add(long, 10.0, 1);
        s.add(short, 1.0, 1);
        let mut out = [NamedEntry { name_off: 0, name_len: 0, value: 0.0, count: 0 }; 4];
        let mut names = [0u8; 8];
        assert_eq!(s.take(&n, &mut out, &mut names), 1);
        assert_eq!(entry_name(&out[0], &names), "ok");
    }

    #[test]
    fn frame_peaks_keep_the_worst_frame() {
        let mut t = Timing::new();
        t.inline_bytes = 4864 - 256;
        t.staged_bytes = 98304;
        t.translate_ticks = 100;
        vk_update_frame_peaks(t.inline_bytes, t.staged_bytes, t.translate_ticks, &mut t.peak);
        assert_eq!(t.peak.peak_bytes, 102912);
        t.inline_bytes += 256;
        t.translate_ticks += 10;
        vk_update_frame_peaks(t.inline_bytes, t.staged_bytes, t.translate_ticks, &mut t.peak);
        assert_eq!(t.peak.peak_bytes, 102912);
        assert_eq!(t.peak.peak_ticks, 100);
    }
}
