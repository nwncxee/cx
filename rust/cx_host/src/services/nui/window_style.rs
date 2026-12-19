//! Render controls for server NUI windows, applied to nuklear's command queue before the GUI pass converts it
//! (`managed/Alloy/Pass/NuiFlush.cs` calls [`apply`] and [`finish`] round the conversion): opacity, the alpha of a
//! window's body fill and border, a fade in and a fade out. Each scales the alpha byte of that window's own commands.
//! A window is keyed by its nuklear name; the keys are `nui.<id>.opacity | background | fadein | fadeout`, read from
//! the server's policy and, under it, from the `nui.policyprobe` debug text. The decisions are
//! `cx_core::alloy::pass::gui`'s; this file walks the queue with them.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use cx_core::alloy::pass::gui as g;
use cx_core::framework::policy_store::RefusalKind;
use cx_core::nui::scrollbars::{nk_cmd_color_count, scale_alpha_u8};

use crate::engine::builds::offset;
use crate::engine::engine_gen::LayoutId;
use crate::platform::clock;
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::knobs::KnobRef;
use crate::runtime::{log, policy};

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_OPACITY: KnobRef = KnobRef::new(b"nui.opacity");

/// Where the fields this file reads sit: the active build's (`live`), or a test's literal layout.
#[derive(Clone, Copy, Debug)]
pub struct NkOffs {
    pub cmd_type: isize,
    pub cmd_next: isize,
    /// The first colour of each command type, `-1` for a type with none.
    pub colour: [isize; 18],
    /// `x, y, w, h` of a filled rectangle, a scissor and an image (`i16, i16, u16, u16`).
    pub fill_box: [isize; 4],
    pub scissor_box: [isize; 4],
    pub image_box: [isize; 4],
    pub image_handle: isize,
    pub win_seq: isize,
    pub win_name: isize,
    pub win_flags: isize,
    pub win_bounds: isize,
    pub win_begin: isize,
    pub win_end: isize,
    pub win_last: isize,
    pub win_next: isize,
    pub ctx_mem: isize,
    pub ctx_allocated: isize,
    pub ctx_seq: isize,
    pub ctx_window_begin: isize,
}

impl NkOffs {
    /// The active build's layout.
    pub fn live() -> Self {
        use LayoutId as L;
        let mut colour = [-1isize; 18];
        let rows = [
            (2, L::NkCmdLineColor),
            (3, L::NkCmdCurveColor),
            (4, L::NkCmdRectColor),
            (5, L::NkCmdRectFilledColor),
            (6, L::NkCmdRectMultiLeft),
            (7, L::NkCmdCircleColor),
            (8, L::NkCmdCircleFilledColor),
            (9, L::NkCmdArcColor),
            (10, L::NkCmdArcFilledColor),
            (11, L::NkCmdTriangleColor),
            (12, L::NkCmdTriangleFilledColor),
            (13, L::NkCmdPolygonColor),
            (14, L::NkCmdPolygonFilledColor),
            (15, L::NkCmdPolylineColor),
            (16, L::NkCmdTextBackground),
            (17, L::NkCmdImageColor),
        ];
        for (t, id) in rows {
            colour[t] = offset(id);
        }
        Self {
            cmd_type: offset(L::NkCmdType),
            cmd_next: offset(L::NkCmdNext),
            colour,
            fill_box: [
                offset(L::NkCmdRectFilledX),
                offset(L::NkCmdRectFilledY),
                offset(L::NkCmdRectFilledW),
                offset(L::NkCmdRectFilledH),
            ],
            scissor_box: [
                offset(L::NkCmdScissorX),
                offset(L::NkCmdScissorY),
                offset(L::NkCmdScissorW),
                offset(L::NkCmdScissorH),
            ],
            image_box: [
                offset(L::NkCmdImageX),
                offset(L::NkCmdImageY),
                offset(L::NkCmdImageW),
                offset(L::NkCmdImageH),
            ],
            image_handle: offset(L::NkCmdImageHandle),
            win_seq: offset(L::NkWinSeq),
            win_name: offset(L::NkWinName),
            win_flags: offset(L::NkWinFlags),
            win_bounds: offset(L::NkWinBounds),
            win_begin: offset(L::NkWinBufBegin),
            win_end: offset(L::NkWinBufEnd),
            win_last: offset(L::NkWinBufLast),
            win_next: offset(L::NkWinNext),
            ctx_mem: offset(L::NkCtxMemPtr),
            ctx_allocated: offset(L::NkCtxMemAllocated),
            ctx_seq: offset(L::NkCtxSeq),
            ctx_window_begin: offset(L::NkCtxWindowBegin),
        }
    }
}

#[inline]
unsafe fn rd<T: Copy>(at: isize) -> T {
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<T>(at as usize)) }
}

#[inline]
unsafe fn wr<T: Copy>(at: isize, v: T) {
    unsafe { core::ptr::write_unaligned(core::ptr::with_exposed_provenance_mut::<T>(at as usize), v) }
}

/// A command's box as nuklear stores it.
#[derive(Clone, Copy, PartialEq, Eq)]
struct NkBox {
    x: i16,
    y: i16,
    w: u16,
    h: u16,
}

impl NkBox {
    unsafe fn at(cmd: isize, offs: &[isize; 4]) -> Self {
        unsafe {
            Self {
                x: rd(cmd + offs[0]),
                y: rd(cmd + offs[1]),
                w: rd(cmd + offs[2]),
                h: rd(cmd + offs[3]),
            }
        }
    }

    /// The bottom edge of a box with area, or `None`.
    fn bottom(self) -> Option<f32> {
        (self.w > 0 && self.h > 0).then(|| (self.y as i32 + self.h as i32) as f32)
    }
}

/// One window's resolved properties. `epoch` is the policy epoch they were read at.
struct Style {
    id: Vec<u8>,
    opacity: f32,
    background: f32,
    fade_in_ms: f32,
    fade_out_ms: f32,
    epoch: i32,
    opened_at: i64,
    last_frame: i64,
    ghost_at: i64,
    said: bool,
    /// The window's last frame of commands (offsets relative to its start), kept while it has a fade out; the
    /// scratch copy a ghost draws from; the stand-in window carrying it. Eight-byte words, so the copies keep the
    /// queue's alignment; heap blocks, so moving the style does not move what nuklear reads.
    snap: Vec<u64>,
    work: Vec<u64>,
    fake: Option<Box<[u64; g::FAKE_WINDOW_BYTES / 8]>>,
    snap_len: usize,
    snap_last: u64,
    bounds: [f32; 4],
    snap_valid: bool,
}

impl Style {
    fn new(id: Vec<u8>) -> Self {
        Self {
            id,
            opacity: 1.0,
            background: 1.0,
            fade_in_ms: 0.0,
            fade_out_ms: 0.0,
            epoch: -1,
            opened_at: 0,
            last_frame: -2,
            ghost_at: 0,
            said: false,
            snap: Vec::new(),
            work: Vec::new(),
            fake: None,
            snap_len: 0,
            snap_last: 0,
            bounds: [0.0; 4],
            snap_valid: false,
        }
    }

    fn plain(&self) -> bool {
        g::plain(self.opacity, self.background, self.fade_in_ms, self.fade_out_ms)
    }
}

/// Everything this file remembers about the windows it has seen.
struct WindowStyleState {
    /// In the order windows were first seen: ghosts link in that order.
    styles: Vec<Style>,
    index: BTreeMap<u64, usize>,
    /// The probe's `key=value` pairs, keys in lower case.
    probe: Vec<(Vec<u8>, Vec<u8>)>,
    probe_text: Vec<u8>,
    frame: i64,
    keys_epoch: i32,
    has_keys: bool,
    /// While ghosts are linked: the real window list's last window (zero = the list was empty) and the real queue end.
    linked: bool,
    real_tail: isize,
    real_allocated: u64,
}

impl WindowStyleState {
    fn new() -> Self {
        Self {
            styles: Vec::new(),
            index: BTreeMap::new(),
            probe: Vec::new(),
            probe_text: Vec::new(),
            frame: 0,
            keys_epoch: -1,
            has_keys: false,
            linked: false,
            real_tail: 0,
            real_allocated: 0,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<WindowStyleState>> = LazyGlobal::new();

fn state() -> &'static SpinMutex<WindowStyleState> {
    STATE.get_or_init(|| SpinMutex::new(WindowStyleState::new()))
}

/// The ticks a fade measures by and their rate (the managed `Stopwatch`'s).
fn now() -> (i64, i64) {
    (clock::monotonic_ticks(), clock::tick_frequency().max(1))
}

fn trim(s: &[u8]) -> &[u8] {
    s.trim_ascii()
}

/// The debug knob's `key=value;key=value` text as a fallback under the server's own keys, so the live harness can
/// drive the same keys without a server. Cold: allocates when the text changes; every window rereads its keys then.
pub fn set_probe(text: &[u8]) {
    let mut s = state().lock();
    if s.probe_text.as_slice() == text {
        return;
    }
    s.probe_text = text.to_vec();
    s.probe.clear();
    for line in text.split(|&b| b == b';') {
        let line = trim(line);
        let Some(eq) = line.iter().position(|&b| b == b'=') else { continue };
        if eq == 0 {
            continue;
        }
        let key = trim(&line[..eq]).to_ascii_lowercase();
        let value = trim(&line[eq + 1..]).to_vec();
        match s.probe.iter_mut().find(|(k, _)| *k == key) {
            Some(pair) => pair.1 = value,
            None => s.probe.push((key, value)),
        }
    }
    for st in &mut s.styles {
        st.epoch = -1;
    }
}

/// Does any window have a property to apply? False skips the walk.
fn any_keys(s: &mut WindowStyleState) -> bool {
    if !s.probe.is_empty() || K_OPACITY.f32_or(1.0) < 0.999 {
        return true;
    }
    let epoch = policy::epoch();
    if epoch != s.keys_epoch {
        s.keys_epoch = epoch;
        s.has_keys = policy::has_prefix(b"nui.");
    }
    s.has_keys
}

fn key(id: &[u8], prop: &[u8]) -> Vec<u8> {
    let mut k = Vec::with_capacity(5 + id.len() + prop.len());
    k.extend_from_slice(b"nui.");
    k.extend_from_slice(id);
    k.push(b'.');
    k.extend_from_slice(prop);
    k
}

/// One window's policy keys. Cold: allocates, runs when a window is first seen and when the policy moves.
fn read(st: &mut Style, probe: &[(Vec<u8>, Vec<u8>)], get: &dyn Fn(&[u8]) -> Option<Vec<u8>>) {
    let mut vals = [0f32; 4];
    for (i, prop) in g::PROPS.iter().enumerate() {
        let k = key(&st.id, prop);
        let found = get(&k).or_else(|| {
            let lower = k.to_ascii_lowercase();
            probe.iter().find(|(pk, _)| *pk == lower).map(|(_, v)| v.clone())
        });
        let v = match found {
            None => g::default_prop(i),
            Some(text) => match g::parse_number(&text) {
                Some(v) => v,
                None => {
                    policy::refusal_add(RefusalKind::Window, &k, &text, b"not a number", false);
                    g::default_prop(i)
                }
            },
        };
        vals[i] = g::clamp_prop(i, v);
    }
    st.opacity = vals[0];
    st.background = vals[1];
    st.fade_in_ms = vals[2];
    st.fade_out_ms = vals[3];
}

/// The style of the window at `win`, made on first sight (cold: allocates and logs) and reread when the epoch moved.
unsafe fn style_of(s: &mut WindowStyleState, o: &NkOffs, win: isize, epoch: i32) -> usize {
    let name = unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>((win + o.win_name) as usize), g::NAME_BYTES) };
    let h = g::name_hash(name);
    let at = match s.index.get(&h) {
        Some(&at) => at,
        None => {
            let id = g::id_of(g::name_bytes(name)).to_vec();
            log::global_info(&format!("NuiWindows: window '{}' seen", String::from_utf8_lossy(&id)));
            s.styles.push(Style::new(id));
            let at = s.styles.len() - 1;
            s.index.insert(h, at);
            at
        }
    };
    if s.styles[at].epoch != epoch {
        let WindowStyleState { styles, probe, .. } = s;
        read(&mut styles[at], probe, &|k: &[u8]| policy::try_get_prop(k));
        styles[at].epoch = epoch;
    }
    at
}

/// Apply every property to this frame's windows. Hot while a policy is held, allocation-free once each window name
/// has been seen. Once per frame, before the conversion and outside its retry loop; `atlas` is the font atlas's
/// texture, the one image a ghost keeps.
///
/// # Safety
/// `ctx` must be nuklear's live context, its window list and command queue as `o` lays them out.
pub unsafe fn apply(o: &NkOffs, ctx: isize, atlas: i32) {
    if !K_ENABLED.bool_or(true) {
        return;
    }
    let mut guard = state().lock();
    let s = &mut *guard;
    if !any_keys(s) {
        return;
    }
    let (now, freq) = now();
    s.frame += 1;
    let frame = s.frame;
    let epoch = policy::epoch();
    let global_bg = g::global_background(K_OPACITY.f32_or(1.0));
    let motion = crate::services::nui::scrollbars::motion_dur_scale();
    let (mem, allocated, seq): (isize, u64, u32) = unsafe { (rd(ctx + o.ctx_mem), rd(ctx + o.ctx_allocated), rd(ctx + o.ctx_seq)) };
    let mut w: isize = unsafe { rd(ctx + o.ctx_window_begin) };
    let mut walked = 0u32;
    while w != 0 && walked < g::MAX_COMMANDS {
        walked += 1;
        let next: isize = unsafe { rd(w + o.win_next) };
        let (wseq, flags, begin, end): (u32, u32, u64, u64) =
            unsafe { (rd(w + o.win_seq), rd(w + o.win_flags), rd(w + o.win_begin), rd(w + o.win_end)) };
        if wseq != seq || flags & g::WIN_HIDDEN != 0 || begin >= end {
            w = next;
            continue;
        }
        let at = unsafe { style_of(s, o, w, epoch) };
        let st = &mut s.styles[at];
        let opened = g::opened(st.last_frame, frame);
        st.last_frame = frame;
        if opened {
            st.opened_at = now;
        }
        if st.plain() && global_bg >= 1.0 {
            w = next;
            continue;
        }
        let fade_in_ms = st.fade_in_ms * motion;
        let fade_out_ms = st.fade_out_ms * motion;
        if fade_out_ms > 0.0 {
            unsafe { snapshot(o, st, mem, w, allocated) };
        } else {
            st.snap_valid = false;
        }
        let mut f = st.opacity;
        if fade_in_ms > 0.0 {
            f *= g::fade(now - st.opened_at, freq, fade_in_ms);
        }
        let bg = st.background * global_bg;
        if f >= 1.0 && bg >= 1.0 {
            w = next;
            continue;
        }
        let found = unsafe { scale_window(o, mem, allocated, w, f, bg) };
        if !st.said && st.background < 1.0 {
            st.said = true;
            log::global_info(&format!(
                "NuiWindows: '{}' background {}: {}",
                String::from_utf8_lossy(&st.id),
                st.background,
                if found { "chrome up to the content fill" } else { "no engine chrome, nothing faded" }
            ));
        }
        w = next;
    }
    unsafe { link_ghosts(o, s, ctx, mem, now, freq, frame, atlas, global_bg, motion) };
}

/// A closed window's ghost: its last commands, copied into scratch memory outside the queue and linked as one more
/// window on top for the length of the fade out. A stand-in `nk_window` carries them, and the queue's end is lifted
/// for the conversion so offsets that reach past it still walk. [`finish`] undoes both.
#[allow(clippy::too_many_arguments)]
unsafe fn link_ghosts(
    o: &NkOffs,
    s: &mut WindowStyleState,
    ctx: isize,
    mem: isize,
    now: i64,
    freq: i64,
    frame: i64,
    atlas: i32,
    global_bg: f32,
    motion: f32,
) {
    let mut tail: isize = 0;
    let mut w: isize = unsafe { rd(ctx + o.ctx_window_begin) };
    let mut walked = 0u32;
    while w != 0 && walked < g::MAX_COMMANDS {
        walked += 1;
        tail = w;
        w = unsafe { rd(w + o.win_next) };
    }
    let seq: u32 = unsafe { rd(ctx + o.ctx_seq) };
    let mut prev = tail;
    let WindowStyleState { styles, linked, real_tail, real_allocated, .. } = s;
    for st in styles.iter_mut() {
        let fade_out_ms = st.fade_out_ms * motion;
        if fade_out_ms <= 0.0 || !st.snap_valid || st.last_frame == frame {
            st.ghost_at = 0;
            continue;
        }
        st.ghost_at = g::ghost_start(st.last_frame, frame, st.ghost_at, now);
        if st.ghost_at == 0 {
            continue;
        }
        let t = g::fade_out_t(now - st.ghost_at, freq, fade_out_ms);
        if t >= 1.0 {
            st.ghost_at = 0;
            st.snap_valid = false;
            continue;
        }
        let fake = unsafe { build_ghost(o, st, mem, seq, atlas, st.opacity * (1.0 - t), global_bg) };
        if !*linked {
            *linked = true;
            *real_tail = tail;
            *real_allocated = unsafe { rd(ctx + o.ctx_allocated) };
            unsafe { wr(ctx + o.ctx_allocated, u64::MAX) };
        }
        if prev == 0 {
            unsafe { wr(ctx + o.ctx_window_begin, fake) };
        } else {
            unsafe { wr(prev + o.win_next, fake) };
        }
        prev = fake;
    }
}

/// Put the window list and the queue end back as the engine left them. After the conversion, before the clear.
///
/// # Safety
/// `ctx` must be the context [`apply`] last ran on.
pub unsafe fn finish(o: &NkOffs, ctx: isize) {
    let mut s = state().lock();
    if !s.linked {
        return;
    }
    if s.real_tail == 0 {
        unsafe { wr::<isize>(ctx + o.ctx_window_begin, 0) };
    } else {
        unsafe { wr::<isize>(s.real_tail + o.win_next, 0) };
    }
    unsafe { wr(ctx + o.ctx_allocated, s.real_allocated) };
    s.linked = false;
}

fn grow(v: &mut Vec<u64>, bytes: usize) {
    let words = bytes.div_ceil(8);
    if v.len() < words {
        let want = words.max(v.len() * 2);
        *v = vec![0u64; want];
    }
}

fn bytes_of(v: &mut [u64]) -> isize {
    v.as_mut_ptr().expose_provenance() as isize
}

/// Copy the window's commands out, each `next` made relative to the first. Before the frame's scaling, so the copy
/// keeps the colours the window drew with.
unsafe fn snapshot(o: &NkOffs, st: &mut Style, mem: isize, win: isize, allocated: u64) {
    let (begin, end): (u64, u64) = unsafe { (rd(win + o.win_begin), rd(win + o.win_end)) };
    let len = g::snapshot_len(begin, end, allocated) as usize;
    if len == 0 {
        st.snap_valid = false;
        return;
    }
    grow(&mut st.snap, len);
    let snap = bytes_of(&mut st.snap);
    unsafe {
        core::ptr::copy_nonoverlapping(
            core::ptr::with_exposed_provenance::<u8>((mem + begin as isize) as usize),
            core::ptr::with_exposed_provenance_mut::<u8>(snap as usize),
            len,
        )
    };
    let mut pos = 0u64;
    let mut cmd = snap;
    loop {
        let rel = unsafe { rd::<u64>(cmd + o.cmd_next) }.wrapping_sub(begin);
        unsafe { wr(cmd + o.cmd_next, rel) };
        if !g::chain_continues(rel, pos, len as u64) {
            break;
        }
        pos = rel;
        cmd = snap + rel as isize;
    }
    st.snap_len = len;
    st.snap_last = unsafe { rd::<u64>(win + o.win_last) }.wrapping_sub(begin);
    for (i, b) in st.bounds.iter_mut().enumerate() {
        *b = unsafe { rd(win + o.win_bounds + 4 * i as isize) };
    }
    st.snap_valid = true;
}

/// The stand-in window over a scaled copy of the snapshot. Images other than the font atlas are blanked: their
/// textures die with the window, and a name the engine has freed draws garbage.
unsafe fn build_ghost(o: &NkOffs, st: &mut Style, mem: isize, seq: u32, atlas: i32, factor: f32, global_bg: f32) -> isize {
    let len = st.snap_len;
    grow(&mut st.work, len);
    let snap = bytes_of(&mut st.snap);
    let work = bytes_of(&mut st.work);
    unsafe {
        core::ptr::copy_nonoverlapping(
            core::ptr::with_exposed_provenance::<u8>(snap as usize),
            core::ptr::with_exposed_provenance_mut::<u8>(work as usize),
            len,
        )
    };
    let at = (work as u64).wrapping_sub(mem as u64);
    let mut pos = 0u64;
    let mut cmd = work;
    loop {
        let rel: u64 = unsafe { rd(cmd + o.cmd_next) };
        let following = work + rel as isize;
        unsafe { wr(cmd + o.cmd_next, at.wrapping_add(rel)) };
        let ty: i32 = unsafe { rd(cmd + o.cmd_type) };
        if ty == g::CMD_IMAGE && unsafe { rd::<i32>(cmd + o.image_handle) } != atlas {
            unsafe { wr::<u8>(cmd + o.colour[g::CMD_IMAGE as usize] + 3, 0) };
        }
        if !g::chain_continues(rel, pos, len as u64) {
            break;
        }
        pos = rel;
        cmd = following;
    }
    let fake = st.fake.get_or_insert_with(|| Box::new([0u64; g::FAKE_WINDOW_BYTES / 8]));
    let fw = fake.as_mut_ptr().expose_provenance() as isize;
    unsafe {
        wr(fw + o.win_seq, seq);
        wr::<u32>(fw + o.win_flags, 0);
        wr(fw + o.win_begin, at);
        wr(fw + o.win_end, at.wrapping_add(len as u64));
        wr(fw + o.win_last, at.wrapping_add(st.snap_last));
        wr::<isize>(fw + o.win_next, 0);
        for (i, b) in st.bounds.iter().enumerate() {
            wr(fw + o.win_bounds + 4 * i as isize, *b);
        }
        scale_window(o, mem, u64::MAX, fw, factor, st.background * global_bg);
    }
    fw
}

/// Scale one window's commands: every colour by `all`, the engine's own chrome by `background` too. `mem` is the
/// queue base. True when the window has engine chrome (only looked for when `background` is below one).
///
/// # Safety
/// `win` must be an `nk_window` whose commands lie in the queue at `mem`, as `o` lays them out.
pub unsafe fn scale_window(o: &NkOffs, mem: isize, allocated: u64, win: isize, all: f32, background: f32) -> bool {
    let (begin, end): (u64, u64) = unsafe { (rd(win + o.win_begin), rd(win + o.win_end)) };
    let end = end.min(allocated);
    let chrome = if background < 1.0 { unsafe { find_chrome_end(o, mem, begin, end) }.0 } else { None };
    let mut off = begin;
    let mut n = 0u32;
    while off < end && n < g::MAX_COMMANDS {
        n += 1;
        let cmd = mem + off as isize;
        let mut f = all;
        if chrome.is_some_and(|at| off <= at) {
            f *= background;
        }
        if f < 1.0 {
            unsafe { scale_command(o, cmd, f) };
        }
        let next: u64 = unsafe { rd(cmd + o.cmd_next) };
        if next <= off {
            break;
        }
        off = next;
    }
    chrome.is_some()
}

/// The engine draws a window's title bar, frame and body before it first clips to the content, then fills the content
/// rectangle once more. A window with no such commands before its first scissor (no title bar, border or fill) has no
/// chrome, and what follows is the server's. The chrome ends at that content fill, or at the scissor when no fill
/// follows it. Also the lowest bottom edge of the filled rectangles and images before that clip, or NaN.
unsafe fn find_chrome_end(o: &NkOffs, mem: isize, begin: u64, end: u64) -> (Option<u64>, f32) {
    let mut bottom = f32::NAN;
    let mut off = begin;
    let mut drawn = false;
    let mut n = 0u32;
    while off < end && n < g::MAX_COMMANDS {
        n += 1;
        let cmd = mem + off as isize;
        let ty: i32 = unsafe { rd(cmd + o.cmd_type) };
        let next: u64 = unsafe { rd(cmd + o.cmd_next) };
        if ty == g::CMD_SCISSOR {
            if !drawn {
                return (None, bottom);
            }
            let mut at = off;
            if next > off && next < end {
                let fill = mem + next as isize;
                if unsafe { rd::<i32>(fill + o.cmd_type) } == g::CMD_RECT_FILLED
                    && unsafe { NkBox::at(fill, &o.fill_box) == NkBox::at(cmd, &o.scissor_box) }
                {
                    at = next;
                }
            }
            return (Some(at), bottom);
        }
        let edge = match ty {
            g::CMD_RECT_FILLED => unsafe { NkBox::at(cmd, &o.fill_box) }.bottom(),
            g::CMD_IMAGE => unsafe { NkBox::at(cmd, &o.image_box) }.bottom(),
            _ => None,
        };
        if let Some(e) = edge
            && (bottom.is_nan() || e > bottom)
        {
            bottom = e;
        }
        drawn = true;
        if next <= off {
            break;
        }
        off = next;
    }
    (None, bottom)
}

/// Scale the alpha byte of every colour in one command.
unsafe fn scale_command(o: &NkOffs, cmd: isize, f: f32) {
    let ty: i32 = unsafe { rd(cmd + o.cmd_type) };
    let count = nk_cmd_color_count(ty);
    if count <= 0 || !(0..18).contains(&ty) || o.colour[ty as usize] < 0 {
        return;
    }
    let first = cmd + o.colour[ty as usize];
    for k in 0..count as isize {
        let a = first + 4 * k + 3;
        unsafe { wr(a, scale_alpha_u8(rd(a), f)) };
    }
}

/// Does `win` draw engine chrome (title bar, border or body fill) before its first content clip? With it, the lowest
/// bottom edge of the filled-rect and image chrome before that clip, NaN when none carried bounds. For a collapsed
/// (`NK_WINDOW_MINIMIZED`) window only the title bar draws before the clip, so that edge is the collapsed bar's.
///
/// # Safety
/// As [`scale_window`].
pub unsafe fn has_chrome(o: &NkOffs, mem: isize, allocated: u64, win: isize) -> (bool, f32) {
    let (begin, end): (u64, u64) = unsafe { (rd(win + o.win_begin), rd(win + o.win_end)) };
    let end = end.min(allocated);
    if end <= begin {
        return (false, f32::NAN);
    }
    let (at, bottom) = unsafe { find_chrome_end(o, mem, begin, end) };
    (at.is_some(), bottom)
}

/// The alpha of a framed window's exterior drop shadow: zero when server policy hides its chrome (`background=0`) or
/// while a fade in is on its opening frame. Off a captured frame (`capturing` false; stock OpenGL, where [`apply`]
/// does not run) one, as engine chrome stays opaque.
///
/// # Safety
/// `win` must be a live `nk_window` as `o` lays it out.
pub unsafe fn shadow_alpha(o: &NkOffs, win: isize, capturing: bool) -> f32 {
    if !capturing {
        return 1.0;
    }
    let global_bg = g::global_background(K_OPACITY.f32_or(1.0));
    let mut guard = state().lock();
    unsafe { alpha_in(&mut guard, o, win, global_bg, policy::epoch()) }
}

/// [`shadow_alpha`] under a held lock, the global background and the policy epoch read once by the caller.
///
/// # Safety
/// As [`shadow_alpha`].
unsafe fn alpha_in(s: &mut WindowStyleState, o: &NkOffs, win: isize, global_bg: f32, epoch: i32) -> f32 {
    if !any_keys(s) {
        return global_bg;
    }
    let at = unsafe { style_of(s, o, win, epoch) };
    let st = &s.styles[at];
    let fade_in_ms = st.fade_in_ms * crate::services::nui::scrollbars::motion_dur_scale();
    let fade_in = (fade_in_ms > 0.0).then(|| {
        let (now, freq) = now();
        g::fade(now - st.opened_at, freq, fade_in_ms)
    });
    let shown = st.opened_at != 0 && st.last_frame == s.frame;
    g::shadow_alpha(st.opacity, st.background * global_bg, fade_in, shown)
}

/// One window's drop-shadow answer: [`has_chrome`]'s found flag and bottom edge, and [`shadow_alpha`] (zero without
/// chrome). The C ABI's record; `NuiHapticsService` reads a frame's worth at once.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shadow {
    pub bottom: f32,
    pub alpha: f32,
    pub found: u8,
    pub pad: [u8; 3],
}

/// [`has_chrome`] and [`shadow_alpha`] for every window of a frame at once: one lock, one knob read and one policy
/// epoch for all of them. `out` takes one answer per window in `wins`; extra entries on either side are left alone.
///
/// # Safety
/// As [`has_chrome`] for each of `wins`.
pub unsafe fn shadows(o: &NkOffs, mem: isize, allocated: u64, wins: &[isize], capturing: bool, out: &mut [Shadow]) {
    let global_bg = if capturing { g::global_background(K_OPACITY.f32_or(1.0)) } else { 1.0 };
    let epoch = if capturing { policy::epoch() } else { 0 };
    let mut guard = capturing.then(|| state().lock());
    for (&win, slot) in wins.iter().zip(out.iter_mut()) {
        let (found, bottom) = unsafe { has_chrome(o, mem, allocated, win) };
        let alpha = match (&mut guard, found) {
            (_, false) => 0.0,
            (None, true) => 1.0,
            (Some(s), true) => unsafe { alpha_in(s, o, win, global_bg, epoch) },
        };
        *slot = Shadow { bottom, alpha, found: u8::from(found), pad: [0; 3] };
    }
}

/// Oracle: commands laid out byte by byte from nuklear's structs at literal offsets (type @0, next @8; a filled
/// rect's box @0x12 and colour @0x1a; a stroked rect's colour @0x1c; text colours @0x18, @0x1c; an image's box @0x10,
/// handle @0x18 and colour @0x30; a scissor's box @0x10), windows at the shipped build's `nk_window` offsets, and
/// alpha values worked out by hand. Ported from the managed pass's self-check.
#[cfg(test)]
mod tests {

    use super::*;
    /// The knob, policy and style stores are process-wide: these tests take turns.
    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    /// Bytes one hand-built command takes, past the largest command's fields.
    const S: usize = 80;

    fn offs() -> NkOffs {
        let mut colour = [-1isize; 18];
        colour[4] = 0x1c;
        colour[5] = 0x1a;
        colour[16] = 0x18;
        colour[17] = 0x30;
        NkOffs {
            cmd_type: 0,
            cmd_next: 8,
            colour,
            fill_box: [0x12, 0x14, 0x16, 0x18],
            scissor_box: [0x10, 0x12, 0x14, 0x16],
            image_box: [0x10, 0x12, 0x14, 0x16],
            image_handle: 0x18,
            win_seq: 0,
            win_name: 0x8,
            win_flags: 0x48,
            win_bounds: 0x4c,
            win_begin: 0x90,
            win_end: 0x98,
            win_last: 0xa0,
            win_next: 0x1c0,
            ctx_mem: 0,
            ctx_allocated: 8,
            ctx_seq: 16,
            ctx_window_begin: 24,
        }
    }

    /// A queue of eight command slots, eight-byte aligned.
    struct Queue(Vec<u64>);

    impl Queue {
        fn new() -> Self {
            Self(vec![0u64; 8 * S / 8])
        }
        fn base(&mut self) -> isize {
            self.0.as_mut_ptr() as isize
        }
        fn bytes(&mut self) -> &mut [u8] {
            let n = self.0.len() * 8;
            unsafe { core::slice::from_raw_parts_mut(self.0.as_mut_ptr() as *mut u8, n) }
        }
        fn head(&mut self, i: usize, ty: i32) {
            let b = self.bytes();
            b[i * S..i * S + 4].copy_from_slice(&ty.to_le_bytes());
            b[i * S + 8..i * S + 16].copy_from_slice(&(((i + 1) * S) as u64).to_le_bytes());
        }
        fn boxed(&mut self, i: usize, at: usize, x: i16, y: i16, w: u16, h: u16) {
            let b = &mut self.bytes()[i * S + at..];
            b[0..2].copy_from_slice(&x.to_le_bytes());
            b[2..4].copy_from_slice(&y.to_le_bytes());
            b[4..6].copy_from_slice(&w.to_le_bytes());
            b[6..8].copy_from_slice(&h.to_le_bytes());
        }
        fn alpha(&mut self, i: usize, colour_at: usize) -> u8 {
            self.bytes()[i * S + colour_at + 3]
        }
        fn set_alpha(&mut self, i: usize, colour_at: usize, a: u8) {
            self.bytes()[i * S + colour_at + 3] = a;
        }
        fn clear(&mut self) {
            self.0.fill(0);
        }
    }

    /// An `nk_window` of 0x200 bytes.
    struct Win(Vec<u64>);

    impl Win {
        fn new(name: &[u8], begin: u64, end: u64) -> Self {
            let mut w = Self(vec![0u64; 0x200 / 8]);
            let p = w.ptr();
            let o = offs();
            unsafe {
                core::ptr::copy_nonoverlapping(name.as_ptr(), (p + o.win_name) as *mut u8, name.len());
                wr(p + o.win_begin, begin);
                wr(p + o.win_end, end);
                for (i, v) in [100f32, 200.0, 300.0, 150.0].iter().enumerate() {
                    wr(p + o.win_bounds + 4 * i as isize, *v);
                }
            }
            w
        }
        fn ptr(&mut self) -> isize {
            self.0.as_mut_ptr() as isize
        }
        fn set_end(&mut self, end: u64) {
            let p = self.ptr();
            unsafe { wr(p + offs().win_end, end) };
        }
    }

    #[test]
    fn opacity_scales_every_colour() {
        let o = offs();
        let mut q = Queue::new();
        q.head(0, 5);
        q.boxed(0, 0x12, 100, 200, 300, 150);
        q.set_alpha(0, 0x1a, 200);
        q.head(1, 4);
        q.boxed(1, 0x14, 100, 200, 300, 150);
        q.set_alpha(1, 0x1c, 100);
        q.head(2, 16);
        q.set_alpha(2, 0x18, 80);
        q.set_alpha(2, 0x1c, 255);
        let mut w = Win::new(b"x", 0, 3 * S as u64);
        let mem = q.base();
        assert!(!unsafe { scale_window(&o, mem, 4 * S as u64, w.ptr(), 0.5, 1.0) }, "no background asked, none found");
        assert_eq!(
            [q.alpha(0, 0x1a), q.alpha(1, 0x1c), q.alpha(2, 0x18), q.alpha(2, 0x1c)],
            [100, 50, 40, 128],
            "opacity 0.5 halves every colour's alpha"
        );

        q.set_alpha(0, 0x1a, 200);
        q.set_alpha(1, 0x1c, 100);
        q.set_alpha(2, 0x18, 80);
        q.set_alpha(2, 0x1c, 255);
        assert!(!unsafe { scale_window(&o, mem, 4 * S as u64, w.ptr(), 1.0, 0.0) }, "no chrome before the first clip");
        assert_eq!([q.alpha(0, 0x1a), q.alpha(1, 0x1c), q.alpha(2, 0x18)], [200, 100, 80], "background 0 leaves the server's commands");

        unsafe { scale_window(&o, mem, 4 * S as u64, w.ptr(), 0.5, 0.5) };
        assert_eq!([q.alpha(0, 0x1a), q.alpha(1, 0x1c), q.alpha(2, 0x1c)], [100, 50, 128], "opacity alone fades what the server drew");

        w.set_end(S as u64);
        q.set_alpha(0, 0x1a, 200);
        q.set_alpha(1, 0x1c, 100);
        unsafe { scale_window(&o, mem, 4 * S as u64, w.ptr(), 0.5, 1.0) };
        assert_eq!([q.alpha(0, 0x1a), q.alpha(1, 0x1c)], [100, 100], "the walk stops at the window's end");
    }

    #[test]
    fn skinned_chrome_ends_at_the_content_fill() {
        let o = offs();
        let mut q = Queue::new();
        for (i, k) in [17, 16, 5, 17, 1, 5, 1, 16].into_iter().enumerate() {
            q.head(i, k);
        }
        q.set_alpha(0, 0x30, 255);
        q.set_alpha(1, 0x1c, 255);
        q.boxed(2, 0x12, 100, 200, 300, 150);
        q.set_alpha(2, 0x1a, 255);
        q.set_alpha(3, 0x30, 255);
        q.boxed(4, 0x10, 104, 204, 292, 142);
        q.boxed(5, 0x12, 104, 204, 292, 142);
        q.set_alpha(5, 0x1a, 255);
        q.set_alpha(7, 0x1c, 255);
        let mut w = Win::new(b"x", 0, 8 * S as u64);
        let mem = q.base();
        assert!(unsafe { scale_window(&o, mem, 8 * S as u64, w.ptr(), 1.0, 0.0) }, "the skinned chrome is found");
        assert_eq!(
            [q.alpha(0, 0x30), q.alpha(1, 0x1c), q.alpha(2, 0x1a), q.alpha(3, 0x30), q.alpha(5, 0x1a)],
            [0; 5],
            "background 0 clears the title bar, frame, body and content fill"
        );
        assert_eq!(q.alpha(7, 0x1c), 255, "...and leaves the widget text");
    }

    #[test]
    fn a_window_starting_at_a_clip_has_no_chrome() {
        let o = offs();
        let mut q = Queue::new();
        q.head(0, 1);
        q.boxed(0, 0x10, 100, 200, 300, 150);
        q.head(1, 5);
        q.boxed(1, 0x12, 100, 200, 300, 150);
        q.set_alpha(1, 0x1a, 255);
        q.head(2, 1);
        let mut w = Win::new(b"x", 0, 3 * S as u64);
        let mem = q.base();
        assert!(!unsafe { has_chrome(&o, mem, 8 * S as u64, w.ptr()) }.0);
        assert!(!unsafe { scale_window(&o, mem, 8 * S as u64, w.ptr(), 1.0, 0.0) });
        assert_eq!(q.alpha(1, 0x1a), 255, "its first fill is the server's, even at the window's size");
    }

    #[test]
    fn chrome_bottom_is_the_lowest_box_before_the_clip() {
        let o = offs();
        let mut q = Queue::new();
        q.head(0, 17);
        q.boxed(0, 0x10, 100, 200, 300, 6);
        q.head(1, 17);
        q.boxed(1, 0x10, 100, 206, 300, 14);
        q.head(2, 17);
        q.boxed(2, 0x10, 100, 220, 300, 6);
        q.head(3, 16);
        q.head(4, 1);
        let mut w = Win::new(b"x", 0, 5 * S as u64);
        let mem = q.base();
        assert_eq!(unsafe { has_chrome(&o, mem, 8 * S as u64, w.ptr()) }, (true, 226.0), "the 9-slice header's bottom");

        q.clear();
        q.head(0, 16);
        q.head(1, 1);
        w.set_end(2 * S as u64);
        let (found, bottom) = unsafe { has_chrome(&o, mem, 8 * S as u64, w.ptr()) };
        assert!(found && bottom.is_nan(), "no filled rect or image before the clip leaves NaN");

        w.set_end(0);
        let (found, bottom) = unsafe { has_chrome(&o, mem, 8 * S as u64, w.ptr()) };
        assert!(!found && bottom.is_nan(), "an empty window has none");
    }

    fn reset() {
        *state().lock() = WindowStyleState::new();
        crate::services::nui::scrollbars::set_motion_mode(2);
    }

    #[test]
    fn the_probe_reads_under_the_policy() {
        let _g = TEST_LOCK.lock();
        reset();
        set_probe(b" nui.inv.opacity=0.5; NUI.inv.background = 2 ;nui.inv.fadein=150;=7;junk");
        let s = state().lock();
        let mut st = Style::new(b"inv".to_vec());
        read(&mut st, &s.probe, &|_: &[u8]| None);
        assert_eq!((st.opacity, st.background, st.fade_in_ms, st.fade_out_ms), (0.5, 1.0, 150.0, 0.0));
        read(&mut st, &s.probe, &|k: &[u8]| (k == b"nui.inv.opacity").then(|| b"banana".to_vec()));
        assert_eq!(st.opacity, 1.0, "a bad number falls back to opaque");
        read(&mut st, &s.probe, &|k: &[u8]| (k == b"nui.inv.opacity").then(|| b"0.25".to_vec()));
        assert_eq!(st.opacity, 0.25, "the server's key wins over the probe");
        assert!(Style::new(Vec::new()).plain());
    }

    #[test]
    fn player_opacity_alone_wakes_the_walk() {
        let _g = TEST_LOCK.lock();
        reset();
        let slot = crate::runtime::knobs::bind_f32(b"nui.opacity", 1.0, 1.0).expect("bind opacity");
        assert!(!any_keys(&mut state().lock()), "opacity 1 and no keys skip the walk");
        crate::runtime::knobs::set_live(slot, 0.5f32.to_bits() as u64);
        assert!(any_keys(&mut state().lock()), "a lower nui.opacity applies");
        crate::runtime::knobs::set_live(slot, 1.0f32.to_bits() as u64);
    }

    /// A context of 32 bytes at the test's own offsets.
    struct Ctx(Vec<u64>);

    impl Ctx {
        fn new(mem: isize, allocated: u64, seq: u32, first: isize) -> Self {
            let mut c = Self(vec![0u64; 4]);
            let p = c.ptr();
            let o = offs();
            unsafe {
                wr(p + o.ctx_mem, mem);
                wr(p + o.ctx_allocated, allocated);
                wr(p + o.ctx_seq, seq);
                wr(p + o.ctx_window_begin, first);
            }
            c
        }
        fn ptr(&mut self) -> isize {
            self.0.as_mut_ptr() as isize
        }
        fn first(&mut self) -> isize {
            let p = self.ptr();
            unsafe { rd(p + offs().ctx_window_begin) }
        }
        fn allocated(&mut self) -> u64 {
            let p = self.ptr();
            unsafe { rd(p + offs().ctx_allocated) }
        }
    }

    #[test]
    fn a_closed_window_fades_out_as_a_linked_ghost() {
        let _g = TEST_LOCK.lock();
        reset();
        set_probe(b"nui.ghosty.opacity=0.5;nui.ghosty.fadeout=100000");
        let o = offs();
        let mut q = Queue::new();
        q.head(0, 5);
        q.boxed(0, 0x12, 100, 200, 300, 150);
        q.set_alpha(0, 0x1a, 200);
        q.head(1, 17);
        q.set_alpha(1, 0x30, 255);
        q.head(2, 16);
        q.set_alpha(2, 0x1c, 255);
        let mem = q.base();
        let mut w = Win::new(b"JsonWindow::ghosty\0", 0, 3 * S as u64);
        let wp = w.ptr();
        let mut c = Ctx::new(mem, 8 * S as u64, 7, wp);
        unsafe { wr(wp + o.win_seq, 7u32) };

        unsafe { apply(&o, c.ptr(), 42) };
        assert_eq!(q.alpha(0, 0x1a), 100, "opacity 0.5 on the open window");
        unsafe { finish(&o, c.ptr()) };
        assert_eq!(c.first(), wp, "nothing linked while the window is open");

        // The window closes: nuklear no longer lists it.
        unsafe { wr::<isize>(c.ptr() + o.ctx_window_begin, 0) };
        unsafe { apply(&o, c.ptr(), 42) };
        let fake = c.first();
        assert!(fake != 0 && fake != wp, "the ghost is linked as the only window");
        assert_eq!(c.allocated(), u64::MAX, "the queue end is lifted for the conversion");
        let (begin, end): (u64, u64) = unsafe { (rd(fake + o.win_begin), rd(fake + o.win_end)) };
        assert_eq!(end - begin, 3 * S as u64);
        let ghost = mem.wrapping_add(begin as isize);
        let a0: u8 = unsafe { rd(ghost + 0x1a + 3) };
        assert_eq!(a0, 100, "the ghost scales the snapshot's own colours (200 at opacity 0.5)");
        let img: u8 = unsafe { rd(ghost + S as isize + 0x30 + 3) };
        assert_eq!(img, 0, "an image that is not the font atlas is blanked");
        let next: u64 = unsafe { rd(ghost + 8) };
        assert_eq!(next, begin + S as u64, "the copy's chain is rebased onto the queue");
        unsafe { finish(&o, c.ptr()) };
        assert_eq!(c.first(), 0, "finish empties the list again");
        assert_eq!(c.allocated(), 8 * S as u64, "...and restores the queue end");
    }

    #[test]
    fn shadows_follow_the_window_properties() {
        let _g = TEST_LOCK.lock();
        reset();
        let o = offs();
        let mut w = Win::new(b"JsonWindow::shady\0", 0, S as u64);
        assert_eq!(unsafe { shadow_alpha(&o, w.ptr(), false) }, 1.0, "off a captured frame the chrome is opaque");
        set_probe(b"nui.shady.background=0");
        assert_eq!(unsafe { shadow_alpha(&o, w.ptr(), true) }, 0.0, "background 0 hides the shadow");
        set_probe(b"nui.shady.background=0.5;nui.shady.opacity=0.5");
        assert_eq!(unsafe { shadow_alpha(&o, w.ptr(), true) }, 0.25);
    }

    #[test]
    fn a_frame_of_shadows_answers_as_each_window_alone() {
        let _g = TEST_LOCK.lock();
        reset();
        let o = offs();
        let mut q = Queue::new();
        q.head(0, 17);
        q.boxed(0, 0x10, 100, 200, 300, 6);
        q.head(1, 16);
        q.head(2, 1);
        let mut framed = Win::new(b"JsonWindow::shady\0", 0, 3 * S as u64);
        let mut empty = Win::new(b"JsonWindow::bare\0", 0, 0);
        let mem = q.base();
        set_probe(b"nui.shady.background=0.5;nui.shady.opacity=0.5");
        let wins = [framed.ptr(), empty.ptr()];
        for capturing in [false, true] {
            let mut out = [Shadow::default(); 3];
            out[2].alpha = 7.0;
            unsafe { shadows(&o, mem, 8 * S as u64, &wins, capturing, &mut out) };
            for (i, &w) in wins.iter().enumerate() {
                let (found, bottom) = unsafe { has_chrome(&o, mem, 8 * S as u64, w) };
                let alpha = if found { unsafe { shadow_alpha(&o, w, capturing) } } else { 0.0 };
                assert_eq!(out[i].found, u8::from(found), "window {i}, capturing {capturing}");
                assert_eq!(out[i].bottom.to_bits(), bottom.to_bits());
                assert_eq!(out[i].alpha, alpha);
            }
            assert_eq!(out[2].alpha, 7.0, "an answer past the windows is left alone");
        }
        assert_eq!(out_alpha(&o, mem, framed.ptr()), 0.25, "the framed window's own properties");
    }

    fn out_alpha(o: &NkOffs, mem: isize, win: isize) -> f32 {
        let mut out = [Shadow::default()];
        unsafe { shadows(o, mem, 8 * S as u64, &[win], true, &mut out) };
        out[0].alpha
    }
}
