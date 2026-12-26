//! What CX draws over, or changes on, a NUI element found by its JSON id (`cx_core::nui::{timers, flipbook, filter}`):
//! timers, flipbooks, live filters, the press opt-out and the text fields that wrap (`super::text_wrap`). A window's
//! `Render` finds the declared elements among its ids, each widget's `Render` notes the rectangle it draws in or fades
//! what it drew, and the flush keeps the part no later window covers for `managed/Services/Nui/NuiOverlay.cs` to draw
//! above the NUI.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use cx_core::nui::element_key::{ElementKeys, WINDOW_MARK, emptied, released};
use cx_core::nui::filter::Filter;
use cx_core::nui::flipbook::Flip;
use cx_core::nui::hit::{MAX_ID_NODES, MAX_WINDOWS, WIN_OUT_OF_PLAY};
use cx_core::nui::overlay::{Edges, MAX_PIECES, visible};
use cx_core::nui::timers::{LINE_BYTES, Place, SWEEP_POINTS, Timer, sweep};
use cx_core::services::panels::PaintVal;

use crate::engine::builds::offset;
use crate::engine::engine_gen::LayoutId;
use crate::engine::engine_gen::views::{NkBuffer, NkContext, NkWindow, Nui__JSON__IdNode, Nui__JSON__JsonWindow};
use crate::platform::clock::monotonic_ms;
use crate::platform::native::std_string_parts;
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::services::nui::hit_test::{self, WindowId};
use crate::services::nui::scrollbars::{mark_cmd_buf, scale_cmd_buf};
use crate::services::nui::widget::WidgetBox;
use crate::services::nui::window_keys::HIDDEN_MS;

/// The policy families, as `managed/Services/Nui/NuiOverlay.cs` numbers them.
pub const TIMER: u32 = 0;
pub const FLIP: u32 = 1;
pub const FILTER: u32 = 2;
pub const PRESS: u32 = 3;
pub const WRAP: u32 = 4;

/// The most keys of one family, and the longest key, in bytes.
const MAX_KEYS: usize = 256;
const MAX_FILTERS: usize = 16;
const MAX_KEY: usize = 128;
/// The most element rectangles overlaid in one frame.
const MAX_ITEMS: usize = 512;
/// `NK_WINDOW_MINIMIZED`: only the title bar is drawn, while the bounds keep the open height.
const WIN_MINIMIZED: u32 = 0x10000;
/// A text field's clipboard, three pointers, stands before its string in `nk_text_edit`.
const EDIT_CLIPBOARD: isize = 3 * core::mem::size_of::<isize>() as isize;
const MAX_FIELD_BYTES: usize = 64 * 1024;

struct Entry<T> {
    key: Vec<u8>,
    value: T,
}

/// One family's keys. A slot number stays its key's until the key is released; 0 names none, so slots count from 1.
struct Family<T> {
    slots: Vec<Option<Entry<T>>>,
    keys: ElementKeys,
    cap: usize,
}

impl<T> Family<T> {
    const fn new(cap: usize) -> Self {
        Self { slots: Vec::new(), keys: ElementKeys::new(), cap }
    }

    fn count(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    fn exact(&mut self, key: &[u8]) -> Option<&mut T> {
        self.slots.iter_mut().flatten().find(|e| e.key.eq_ignore_ascii_case(key)).map(|e| &mut e.value)
    }

    fn set(&mut self, key: &[u8], value: T) -> Result<(), String> {
        if let Some(v) = self.exact(key) {
            *v = value;
            return Ok(());
        }
        let at = match self.slots.iter().position(Option::is_none) {
            Some(i) => i,
            None if self.slots.len() < self.cap => {
                self.slots.push(None);
                self.slots.len() - 1
            }
            None => return Err(format!("{} keys are held already", self.cap)),
        };
        self.slots[at] = Some(Entry { key: key.to_vec(), value });
        self.file();
        Ok(())
    }

    fn drop_where(&mut self, gone: impl Fn(&[u8]) -> bool) {
        for s in &mut self.slots {
            if s.as_ref().is_some_and(|e| gone(&e.key)) {
                *s = None;
            }
        }
        while matches!(self.slots.last(), Some(None)) {
            self.slots.pop();
        }
        self.file();
    }

    fn file(&mut self) {
        self.keys = ElementKeys::new();
        for (i, s) in self.slots.iter().enumerate() {
            if let Some(e) = s {
                self.keys.add(&e.key, i as u32 + 1);
            }
        }
    }

    fn named(&self, window: &[u8], id: &[u8]) -> u32 {
        self.keys.find(window, id).unwrap_or(0)
    }

    fn at(&self, slot: u32) -> Option<&T> {
        let i = (slot as usize).checked_sub(1)?;
        self.slots.get(i)?.as_ref().map(|e| &e.value)
    }

    fn at_mut(&mut self, slot: u32) -> Option<&mut T> {
        let i = (slot as usize).checked_sub(1)?;
        self.slots.get_mut(i)?.as_mut().map(|e| &mut e.value)
    }
}

/// A filter and the window its field was last drawn in, 0 once a whole frame had none: it fades elements of that window
/// alone.
struct Typed {
    filter: Filter,
    window: isize,
    /// That window still has its field in the frame being built.
    kept: bool,
}

/// An element of the window being drawn that some key names.
#[derive(Copy, Clone)]
struct Watch {
    element: isize,
    timer: u32,
    flip: u32,
    input: u32,
    /// The opacity a filter leaves it, 1 when none fades it.
    fade: f32,
    /// Is it a text field that wraps by CX's rows?
    wrap: bool,
}

/// Where an element with a timer or a flipbook was drawn this frame.
#[derive(Copy, Clone)]
struct Item {
    nk_window: isize,
    rect: Edges,
    clip: Edges,
    timer: u32,
    flip: u32,
}

/// The same once the frame is complete, with the parts of it inside its clip that no window covers.
#[derive(Copy, Clone)]
struct Shown {
    rect: Edges,
    pieces: [Edges; MAX_PIECES],
    count: usize,
    timer: u32,
    flip: u32,
}

struct OverlayState {
    timers: Family<Timer>,
    flips: Family<Flip>,
    filters: Family<Typed>,
    presses: Family<bool>,
    wraps: Family<bool>,
    window: isize,
    watched: Vec<Watch>,
    items: Vec<Item>,
    shown: Vec<Shown>,
    /// When the last whole frame was complete.
    drawn_at: u64,
    /// The filter whose field is being drawn, 0 when none is.
    input: u32,
    /// The wrapping text field being drawn, and its box when it is known.
    wrapping: Option<(isize, Option<WidgetBox>)>,
    fading: bool,
    /// The faded elements under the pointer this frame so far, and in the last whole frame.
    faded_now: Vec<isize>,
    faded: Vec<isize>,
}

impl OverlayState {
    const fn new() -> Self {
        Self {
            timers: Family::new(MAX_KEYS),
            flips: Family::new(MAX_KEYS),
            filters: Family::new(MAX_FILTERS),
            presses: Family::new(MAX_KEYS),
            wraps: Family::new(MAX_KEYS),
            window: 0,
            watched: Vec::new(),
            items: Vec::new(),
            shown: Vec::new(),
            drawn_at: 0,
            input: 0,
            wrapping: None,
            fading: false,
            faded_now: Vec::new(),
            faded: Vec::new(),
        }
    }

    fn watch(&mut self, window: &[u8], element: isize, id: &[u8]) {
        let mut fade = 1.0f32;
        for t in self.filters.slots.iter().flatten().map(|e| &e.value) {
            if t.window == self.window && t.filter.covers(id) && t.filter.fades(t.filter.entry(id)) {
                fade = fade.min(t.filter.fade());
            }
        }
        let w = Watch {
            element,
            timer: self.timers.named(window, id),
            flip: self.flips.named(window, id),
            input: self.filters.named(window, id),
            fade,
            wrap: self.wraps.at(self.wraps.named(window, id)).copied().unwrap_or(false),
        };
        if w.timer != 0 || w.flip != 0 || w.input != 0 || w.wrap || fade < 1.0 {
            self.watched.push(w);
        }
        // A field scrolled out of sight is not drawn, and its filter stays on.
        if let Some(t) = self.filters.at_mut(w.input)
            && t.window == self.window
        {
            t.kept = true;
        }
    }

    fn watched(&self, element: isize) -> Option<Watch> {
        let i = self.watched.binary_search_by_key(&element, |w| w.element).ok()?;
        Some(self.watched[i])
    }
}

/// What the widget hooks read without the lock.
struct WatchState {
    /// Does a key name an element of the window being drawn?
    any: AtomicBool,
}

static WATCH: WatchState = WatchState { any: AtomicBool::new(false) };

static STATE: LazyGlobal<SpinMutex<OverlayState>> = LazyGlobal::new();

fn state() -> &'static SpinMutex<OverlayState> {
    STATE.get_or_init(|| SpinMutex::new(OverlayState::new()))
}

/// Sets `<family>.<key>`; an empty value releases it, and under a closing `*` every key that starts so. The error is the
/// reason the line is refused.
pub fn set(family: u32, key: &[u8], value: &str) -> Result<(), String> {
    if key.is_empty() || key.len() > MAX_KEY || key == b"*" {
        return Err(format!("the element id must be 1-{MAX_KEY} bytes"));
    }
    let mut st = state().lock();
    if value.is_empty() {
        let gone = |k: &[u8]| emptied(key, k);
        match family {
            TIMER => st.timers.drop_where(gone),
            FLIP => st.flips.drop_where(gone),
            FILTER => st.filters.drop_where(gone),
            WRAP => st.wraps.drop_where(gone),
            _ => st.presses.drop_where(gone),
        }
        return Ok(());
    }
    match family {
        TIMER => st.timers.set(key, Timer::parse(value, monotonic_ms())?),
        FLIP => st.flips.set(key, Flip::parse(value, monotonic_ms())?),
        FILTER => {
            let mut next = Typed { filter: Filter::parse(value)?, window: 0, kept: false };
            if let Some(old) = st.filters.exact(key) {
                next.filter.type_text(old.filter.typed());
                next.window = old.window;
                next.kept = old.kept;
            }
            st.filters.set(key, next)
        }
        WRAP => st.wraps.set(key, on_or_off(value)?),
        _ => st.presses.set(key, on_or_off(value)?),
    }
}

fn on_or_off(value: &str) -> Result<bool, String> {
    match value.trim() {
        "0" | "false" => Ok(false),
        "1" | "true" => Ok(true),
        _ => Err(String::from("the value is 0 or 1")),
    }
}

/// Drops every key whose full policy key (`name`, the family's with its dot, then the key) starts with `prefix`.
pub fn release(family: u32, name: &[u8], prefix: &[u8]) {
    let gone = |k: &[u8]| released(name, k, prefix);
    let mut st = state().lock();
    match family {
        TIMER => st.timers.drop_where(gone),
        FLIP => st.flips.drop_where(gone),
        FILTER => st.filters.drop_where(gone),
        WRAP => st.wraps.drop_where(gone),
        _ => st.presses.drop_where(gone),
    }
}

pub fn count(family: u32) -> usize {
    let st = state().lock();
    match family {
        TIMER => st.timers.count(),
        FLIP => st.flips.count(),
        FILTER => st.filters.count(),
        WRAP => st.wraps.count(),
        _ => st.presses.count(),
    }
}

/// What `press.<id>` says of an element: `None` when no key names it.
pub fn press(window: &[u8], id: &[u8]) -> Option<bool> {
    let st = state().lock();
    st.presses.at(st.presses.named(window, id)).copied()
}

/// The text the timer `timer.<key>` shows now, written to `dst`: its length, or `None` when there is no such timer.
/// `key` is a timer's own key, or an element id (`<window id>!<id>` with its window) that a prefix key covers.
pub fn timer_text(key: &[u8], dst: &mut [u8]) -> Option<usize> {
    let now = monotonic_ms();
    let line = {
        let mut st = state().lock();
        if let Some(t) = st.timers.exact(key) {
            t.line(now)
        } else {
            let (window, id) = match key.iter().position(|&b| b == WINDOW_MARK) {
                Some(at) => (&key[..at], &key[at + 1..]),
                None => (&key[..0], key),
            };
            let slot = st.timers.named(window, id);
            st.timers.at(slot)?.line(now)
        }
    };
    let text = line.as_bytes();
    let to = dst.get_mut(..text.len())?;
    to.copy_from_slice(text);
    Some(text.len())
}

/// Did a filter fade the element in the frame being drawn or the last whole one? It takes no hover card then.
pub fn is_faded(element: isize) -> bool {
    let st = state().lock();
    st.faded_now.contains(&element) || st.faded.contains(&element)
}

/// Finds the declared elements among the ids of a window about to render.
///
/// # Safety
/// `window` is the live `Nui::JSON::JsonWindow` whose `Render` was called.
pub unsafe fn window_begin(window: isize) {
    WATCH.any.store(false, Ordering::Release);
    let mut st = state().lock();
    st.watched.clear();
    st.window = window;
    st.input = 0;
    st.wrapping = None;
    st.fading = false;
    let idle = st.timers.slots.is_empty()
        && st.flips.slots.is_empty()
        && st.filters.slots.is_empty()
        && st.wraps.slots.is_empty();
    if window == 0 || idle {
        return;
    }
    let name = unsafe { WindowId::read(window) };
    let is_windows = cfg!(target_os = "windows");
    let head = unsafe { Nui__JSON__JsonWindow::new(window).ids_head() };
    let next = |node: isize| unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(node as usize))
    };
    // The map's list: ended by null on Linux, a ring through its head on Windows (`hit_test::resolve_id`).
    let end = if is_windows { head } else { 0 };
    let mut node = if is_windows && head != 0 { next(head) } else { head };
    let mut i = 0;
    while node != 0 && node != end && i < MAX_ID_NODES {
        let n = Nui__JSON__IdNode::new(node);
        let parts = unsafe { std_string_parts(n.key_ptr().cast_const(), is_windows) };
        let len = parts.len as usize;
        if !parts.buf.is_null() && len > 0 && len <= MAX_KEY {
            let id = unsafe { core::slice::from_raw_parts(parts.buf, len) };
            let element = unsafe { n.element() };
            st.watch(name.as_bytes(), element, id);
        }
        node = next(node);
        i += 1;
    }
    st.watched.sort_unstable_by_key(|w| w.element);
    WATCH.any.store(!st.watched.is_empty(), Ordering::Release);
}

/// The window's `Render` returned: its elements may be freed from here on.
pub fn window_end() {
    WATCH.any.store(false, Ordering::Release);
    let mut st = state().lock();
    st.watched.clear();
    st.window = 0;
}

/// What [`enter`] found, for [`leave`] to finish once the widget has drawn.
pub struct Pass {
    output: isize,
    mark: u64,
    fade: f32,
    input: bool,
    wrap: bool,
}

/// A widget is about to draw: notes where its overlays go. `None` when no key names it.
///
/// # Safety
/// `element` and `ctx` are the live widget and `nk_context` of `Widget::Render`; `b` is its box when the caller has it.
pub unsafe fn enter(element: isize, ctx: isize, b: Option<&WidgetBox>) -> Option<Pass> {
    if !WATCH.any.load(Ordering::Acquire) {
        return None;
    }
    let (w, nested) = {
        let st = state().lock();
        (st.watched(element)?, st.fading)
    };
    let nk_window = unsafe { NkContext::new(ctx).current() };
    if nk_window == 0 {
        return None;
    }
    let overlaid = w.timer != 0 || w.flip != 0;
    let at = match b {
        Some(b) => Some(*b),
        None if overlaid || w.wrap => unsafe { hit_test::query(element, ctx) },
        None => None,
    };
    let fades = w.fade < 1.0 && !nested;
    // The window's own `nk_command_buffer`, whose `end` is the window's.
    let output = nk_window + offset(LayoutId::NkWinBufEnd) - offset(LayoutId::NkCmdBufEnd);
    let mark = if fades { unsafe { mark_cmd_buf(output) } } else { 0 };
    let mut st = state().lock();
    if overlaid
        && let Some(b) = at
        && st.items.len() < MAX_ITEMS
    {
        st.items.push(Item {
            nk_window,
            rect: [b.x, b.y, b.x + b.w, b.y + b.h],
            clip: [b.clip_x, b.clip_y, b.clip_x + b.clip_w, b.clip_y + b.clip_h],
            timer: w.timer,
            flip: w.flip,
        });
    }
    if fades {
        st.fading = true;
    }
    if w.input != 0 {
        st.input = w.input;
    }
    if w.wrap {
        st.wrapping = Some((element, at));
    }
    Some(Pass { output, mark, fade: if fades { w.fade } else { 1.0 }, input: w.input != 0, wrap: w.wrap })
}

/// The widget being drawn, when a `wrap.<id>` names it, and its box when it is known.
pub fn wrapped_field() -> Option<(isize, Option<WidgetBox>)> {
    if !WATCH.any.load(Ordering::Acquire) {
        return None;
    }
    state().lock().wrapping
}

/// The pointer is on a widget about to draw, after its [`enter`]: notes it when it draws faded.
pub fn note_hovered(element: isize) {
    if !WATCH.any.load(Ordering::Acquire) {
        return;
    }
    let mut st = state().lock();
    if st.fading && st.faded_now.len() < MAX_ITEMS {
        st.faded_now.push(element);
    }
}

/// The widget [`enter`] answered for has drawn: fades what it appended.
///
/// # Safety
/// The `nk_context` of `enter` is live and its window is still being built.
pub unsafe fn leave(pass: &Pass) {
    if pass.fade < 1.0 {
        unsafe { scale_cmd_buf(pass.output, pass.mark, pass.fade) };
    }
    let mut st = state().lock();
    if pass.fade < 1.0 {
        st.fading = false;
    }
    if pass.input {
        st.input = 0;
    }
    if pass.wrap {
        st.wrapping = None;
    }
}

/// A text field drew and took its input: a filter on it follows what it holds now.
///
/// # Safety
/// `edit` is the live `nk_text_edit` of `nk_edit_buffer`.
pub unsafe fn on_edit(edit: isize) {
    if !WATCH.any.load(Ordering::Acquire) {
        return;
    }
    let mut st = state().lock();
    if st.input == 0 || edit == 0 {
        return;
    }
    let text = NkBuffer::new(edit + EDIT_CLIPBOARD);
    let (mem, len) = unsafe { (text.memory(), text.allocated() as usize) };
    let bytes: &[u8] = if mem == 0 || len == 0 || len > MAX_FIELD_BYTES {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>(mem as usize), len) }
    };
    let typed = match core::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => core::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap_or(""),
    };
    let (slot, window) = (st.input, st.window);
    if let Some(t) = st.filters.at_mut(slot) {
        t.window = window;
        t.kept = true;
        t.filter.type_text(typed);
    }
}

/// The frame's windows are complete: keeps each overlaid element's visible part, and forgets the window of a filter whose
/// field is gone, since another window may get its address. The window list runs back to front.
///
/// # Safety
/// `ctx` is zero or the live `nk_context`, before `nk_clear`.
pub unsafe fn publish(ctx: isize) {
    let mut st = state().lock();
    let st = &mut *st;
    core::mem::swap(&mut st.faded, &mut st.faded_now);
    st.faded_now.clear();
    st.shown.clear();
    st.drawn_at = monotonic_ms();
    for t in st.filters.slots.iter_mut().flatten().map(|e| &mut e.value) {
        if !core::mem::take(&mut t.kept) {
            t.window = 0;
        }
    }
    if ctx != 0 {
        let seq = unsafe { NkContext::new(ctx).seq() };
        for item in &st.items {
            let mut w = unsafe { NkWindow::new(item.nk_window).next() };
            let mut walked = 0;
            let covers = core::iter::from_fn(|| {
                while w != 0 && walked < MAX_WINDOWS {
                    let win = NkWindow::new(w);
                    let b = win.bounds_ptr();
                    let r = unsafe { [*b, *b.add(1), *b + *b.add(2), *b.add(1) + *b.add(3)] };
                    let drawn = unsafe { win.seq() == seq && (win.flags() & (WIN_OUT_OF_PLAY | WIN_MINIMIZED)) == 0 };
                    w = unsafe { win.next() };
                    walked += 1;
                    if drawn {
                        return Some(r);
                    }
                }
                None
            });
            let mut pieces = [[0.0; 4]; MAX_PIECES];
            let count = visible(item.rect, item.clip, covers, &mut pieces);
            if count > 0 {
                st.shown.push(Shown { rect: item.rect, pieces, count, timer: item.timer, flip: item.flip });
            }
        }
    }
    st.items.clear();
}

/// The kinds of [`OverlayOp`].
pub const OP_FILL: u32 = 0;
pub const OP_FAN: u32 = 1;
pub const OP_IMAGE: u32 = 2;
pub const OP_TEXT: u32 = 3;

/// One thing to draw, back to front, inside its `clip`. Mirrored by `RustNuiOverlayOp` (`RustHost.NuiOverlay.cs`).
#[repr(C)]
#[derive(Copy, Clone)]
pub struct OverlayOp {
    pub kind: u32,
    /// The colour as `PaintVal` holds it: RGBA, or the alpha of the role `role - 1`.
    pub color: u32,
    pub role: u32,
    /// How strong it is, on top of its colour's alpha.
    pub alpha: f32,
    /// A text's [`Place`], its size against the usual one, and whether it has a shadow.
    pub place: u32,
    pub size: f32,
    pub shadow: u32,
    /// How many `points` of a fan, or bytes of `text`, are used.
    pub count: u32,
    pub rect: Edges,
    pub clip: Edges,
    pub points: [[f32; 2]; SWEEP_POINTS],
    /// A text's letters, or an image's texture name, in UTF-8.
    pub text: [u8; LINE_BYTES],
}

const _: () = assert!(core::mem::size_of::<OverlayOp>() == 216);

impl OverlayOp {
    fn new(kind: u32, color: PaintVal, rect: Edges, clip: Edges) -> Self {
        Self {
            kind,
            color: color.v,
            role: u32::from(color.role),
            alpha: 1.0,
            place: Place::Centre as u32,
            size: 1.0,
            shadow: 0,
            count: 0,
            rect,
            clip,
            points: [[0.0; 2]; SWEEP_POINTS],
            text: [0; LINE_BYTES],
        }
    }

    fn with_text(mut self, s: &[u8]) -> Self {
        let n = s.len().min(LINE_BYTES);
        self.text[..n].copy_from_slice(&s[..n]);
        self.count = n as u32;
        self
    }
}

/// Writes what the last whole frame's overlays look like now to `out`, which holds `cap`; answers how many, `cap` when
/// there may be more, and none once the NUI is off the screen. Without `flashes` no flash is drawn.
///
/// # Safety
/// `out` is writable for `cap` operations.
pub unsafe fn ops(out: *mut OverlayOp, cap: usize, flashes: bool) -> usize {
    let now = monotonic_ms();
    let st = state().lock();
    if now.saturating_sub(st.drawn_at) > HIDDEN_MS {
        return 0;
    }
    let mut n = 0;
    let mut put = |op: OverlayOp| {
        if n < cap {
            // SAFETY: `n < cap`, and the caller owns `cap` slots.
            unsafe { out.add(n).write(op) };
            n += 1;
        }
    };
    for s in &st.shown {
        for clip in s.pieces.iter().take(s.count).copied() {
            if let Some(f) = st.flips.at(s.flip) {
                if let Some(name) = f.frame(now) {
                    put(OverlayOp::new(OP_IMAGE, f.tint, s.rect, clip).with_text(name.as_bytes()));
                }
                if flashes && let Some((color, left)) = f.flash(now) {
                    put(OverlayOp { alpha: left, ..OverlayOp::new(OP_FILL, color, s.rect, clip) });
                }
            }
            let Some(t) = st.timers.at(s.timer) else {
                continue;
            };
            if t.hidden(now) {
                continue;
            }
            let [x0, y0, x1, y1] = s.rect;
            let share = t.share(now);
            if let Some(color) = t.sweep {
                let mut op = OverlayOp::new(OP_FAN, color, s.rect, clip);
                op.count = sweep(x0, y0, x1 - x0, y1 - y0, share, &mut op.points) as u32;
                if op.count > 0 {
                    put(op);
                }
            }
            if let Some(bar) = t.bar {
                let h = bar.h.min(y1 - y0);
                let (top, bottom) = if bar.top { (y0, y0 + h) } else { (y1 - h, y1) };
                put(OverlayOp::new(OP_FILL, bar.back, [x0, top, x1, bottom], clip));
                if share > 0.0 {
                    put(OverlayOp::new(OP_FILL, bar.color, [x0, top, x0 + (x1 - x0) * share, bottom], clip));
                }
            }
            let line = t.line(now);
            if line.len > 0 {
                put(OverlayOp {
                    place: t.at as u32,
                    size: t.size,
                    shadow: u32::from(t.shadow),
                    ..OverlayOp::new(OP_TEXT, t.color, s.rect, clip).with_text(line.as_bytes())
                });
            }
        }
    }
    n
}
