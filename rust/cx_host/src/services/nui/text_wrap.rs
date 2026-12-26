//! Multi-line NUI text fields that wrap by CX's rows (`wrap.<id>=1`, `cx_core::nui::edit_wrap`).
//!
//! The game wraps a multi-line field itself, but cuts the last glyph of a word wider than the field, moves text between
//! rows while part of it is selected, and puts the caret of End and of a click past a row's end on the next row. Every
//! row nuklear breaks goes through `nk_text_clamp`, so while a declared field draws, that function answers from CX's
//! rows. The text stays nuklear's own and nothing is added to it: its value, its limit, the clipboard and typing work
//! as before. The keys that move by rows are taken before nuklear sees them.

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, Ordering};

use cx_core::nui::edit_wrap::{Caret, EditWrap, Motion, follow};
use cx_core::ui::modifiers::KMOD_CTRL;

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{NkFontTextWidthFn, NkTextClampFn};
use crate::engine::engine_gen::views::{NkContext, NkPanel, NkTextEdit, NkUserFont, NkWindow};
use crate::platform::sdl::raw_mods;
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::nui::color::raw_width;
use crate::services::nui::overlay::wrapped_field;
use crate::services::nui::widget::WidgetBox;
use crate::services::{read_trampoline, store_trampoline};

/// `nk_edit_flags`: read-only, no sideways scrolling, more than one line, and the game's own "do not wrap".
const READ_ONLY: u32 = 0x1;
const NO_SIDE_SCROLL: u32 = 0x100;
const MULTILINE: u32 = 0x400;
const NO_WRAP: u32 = 0x1000;
/// `NK_WINDOW_ROM`: the window takes no input.
const WINDOW_ROM: u32 = 0x2000;

/// `nk_keys` as the game's build numbers them. Home and End are nuklear's "start" and "end of the text".
const KEY_SHIFT: usize = 1;
const KEY_HOME: usize = 20;
const KEY_END: usize = 21;
const ROW_KEYS: [(usize, Motion); 6] = [
    (11, Motion::Up),
    (12, Motion::Down),
    (18, Motion::Home),
    (19, Motion::End),
    (KEY_HOME, Motion::Home),
    (KEY_END, Motion::End),
];

/// How many fields keep their rows from frame to frame, and the longest text laid out.
const MAX_FIELDS: usize = 8;
const MAX_BYTES: usize = 64 * 1024;

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static CLAMP_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// What the clamp hook, which every NUI text goes through, reads without the lock.
struct PassState {
    armed: AtomicBool,
    /// The `nk_text_edit` of the declared field being drawn, 0 when none is.
    edit: AtomicIsize,
}

static PASS: PassState = PassState { armed: AtomicBool::new(false), edit: AtomicIsize::new(0) };

struct Field {
    element: isize,
    used: u64,
    wrap: EditWrap,
    /// The x that up and down keep, and the caret the last of them left.
    goal: Option<(usize, f32)>,
}

struct WrapState {
    fields: Vec<Field>,
    /// The field being drawn.
    current: usize,
    clock: u64,
}

impl WrapState {
    /// Makes the field of `element` the current one, in place of the one longest unused when there is no room.
    fn open(&mut self, element: isize) {
        self.clock += 1;
        self.current = match self.fields.iter().position(|f| f.element == element) {
            Some(i) => i,
            None => {
                let new = Field { element, used: 0, wrap: EditWrap::new(), goal: None };
                if self.fields.len() < MAX_FIELDS {
                    self.fields.push(new);
                    self.fields.len() - 1
                } else {
                    let oldest = (0..self.fields.len()).min_by_key(|&i| self.fields[i].used).unwrap_or(0);
                    self.fields[oldest] = new;
                    oldest
                }
            }
        };
        self.fields[self.current].used = self.clock;
    }

    fn field(&mut self) -> Option<&mut Field> {
        self.fields.get_mut(self.current)
    }
}

static STATE: LazyGlobal<SpinMutex<WrapState>> = LazyGlobal::new();

fn state() -> &'static SpinMutex<WrapState> {
    STATE.get_or_init(|| SpinMutex::new(WrapState { fields: Vec::new(), current: 0, clock: 0 }))
}

/// Hooks the text clamp. Without it the game wraps as it always does and the capability is not advertised.
pub fn init(ctx: &mut HostContext<'_>) {
    const TAG: &str = "NuiTextWrap";
    let classes = ["NkContext", "NkWindow", "NkPanel", "NkBuffer", "NkTextEdit", "NkUserFont"];
    let ok = crate::services::require_syms(ctx, &[SymId::NkTextClamp], TAG)
        && crate::services::require_classes(ctx, &classes, TAG)
        && {
            let orig = ctx.hooks.install_sym(SymId::NkTextClamp, on_clamp as *const () as usize as isize);
            store_trampoline(&CLAMP_ORIG, orig)
        };
    PASS.armed.store(ok, Ordering::Release);
    if !ok {
        ctx.log.always("NuiTextWrap: nk_text_clamp did not hook -- text fields wrap as the stock client does");
    }
}

/// Can this client wrap a field by its own rows?
pub fn armed() -> bool {
    PASS.armed.load(Ordering::Acquire)
}

#[derive(Copy, Clone)]
struct Font {
    data: isize,
    height: f32,
    width: NkFontTextWidthFn,
}

impl Font {
    /// # Safety
    /// `font` is zero or a live `nk_user_font`.
    unsafe fn read(font: isize) -> Option<Self> {
        if font == 0 {
            return None;
        }
        let f = NkUserFont::new(font);
        unsafe { Some(Self { data: f.user_data(), height: f.height(), width: raw_width(f.width())? }) }
    }

    fn key(&self) -> (isize, u32) {
        (self.data, self.height.to_bits())
    }

    fn measure(self) -> impl Fn(&[u8]) -> f32 {
        // SAFETY: the font of the frame being built is live, and the glyph's bytes are.
        move |glyph| unsafe { (self.width)(self.data, self.height, glyph.as_ptr().cast_mut(), glyph.len() as i32) }
    }
}

/// The text a field holds, or `None` when it is longer than CX lays out.
///
/// # Safety
/// `edit` is a live `nk_text_edit`, and nothing changes its text while the answer is held.
unsafe fn text_of<'a>(edit: isize) -> Option<&'a [u8]> {
    let text = NkTextEdit::new(edit).text();
    let (mem, len) = unsafe { (text.memory(), text.allocated() as usize) };
    if len == 0 {
        Some(&[])
    } else if mem == 0 || len > MAX_BYTES {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<u8>(mem as usize), len) })
    }
}

fn caret_of(e: NkTextEdit) -> Caret {
    let n = |v: i32| v.max(0) as usize;
    unsafe { Caret { at: n(e.cursor()), from: n(e.select_start()), to: n(e.select_end()) } }
}

fn put_caret(e: NkTextEdit, c: Caret) {
    unsafe {
        e.set_cursor(c.at as i32);
        e.set_select_start(c.from as i32);
        e.set_select_end(c.to as i32);
    }
}

/// How a field's rows stand on the screen, as `nk_do_edit` works it out.
struct RowBox {
    top: f32,
    view: f32,
    row: f32,
}

impl RowBox {
    /// # Safety
    /// `c` is the live `nk_context`.
    unsafe fn of(c: NkContext, area: Option<WidgetBox>, font: &Font) -> Option<Self> {
        let b = area?;
        let (edge, row) = unsafe { (c.edit_pad_y() + c.edit_border(), font.height + c.edit_row_pad()) };
        (row > 0.0).then_some(Self { top: b.y + edge, view: b.h - 2.0 * edge, row })
    }

    fn show(&self, e: NkTextEdit, row: usize) {
        unsafe { e.set_scroll_y(follow(row, self.row, self.view, e.scroll_y())) };
    }
}

/// A declared field between [`begin`] and [`end`].
pub struct Session {
    /// The flags to draw it with.
    pub flags: u32,
    edit: isize,
    area: Option<WidgetBox>,
    /// The caret, the text's length and the scroll offset nuklear starts from.
    caret: Caret,
    len: usize,
    scroll: f32,
    /// The key records taken from nuklear, by key.
    taken: [Option<[i32; 2]>; ROW_KEYS.len()],
}

/// A text field is about to draw: when a `wrap.<id>` names it, takes the keys that move by rows and lets the clamp answer
/// from its rows until [`end`].
///
/// # Safety
/// The arguments are those of `nk_edit_buffer`, on the thread that builds the NUI.
pub unsafe fn begin(ctx: isize, flags: u32, edit: isize) -> Option<Session> {
    if flags & MULTILINE == 0 || ctx == 0 || edit == 0 || !armed() || !K_ENABLED.bool_or(true) {
        return None;
    }
    let (element, area) = wrapped_field()?;
    let text = unsafe { text_of(edit) }?;
    let (c, e) = (NkContext::new(ctx), NkTextEdit::new(edit));
    let mut s = Session {
        flags: (flags | NO_SIDE_SCROLL) & !NO_WRAP,
        edit,
        area,
        caret: caret_of(e),
        len: text.len(),
        scroll: 0.0,
        taken: [None; ROW_KEYS.len()],
    };
    let mut st = state().lock();
    st.open(element);
    if let Some(f) = st.field()
        && unsafe { takes_keys(c, e, flags) }
    {
        unsafe { move_by_keys(c, e, f, text, &mut s) };
    }
    s.scroll = unsafe { e.scroll_y() };
    PASS.edit.store(edit, Ordering::Release);
    Some(s)
}

/// Would nuklear give this field the keyboard?
unsafe fn takes_keys(c: NkContext, e: NkTextEdit, flags: u32) -> bool {
    unsafe {
        let window = c.current();
        if window == 0 || flags & READ_ONLY != 0 || e.active() == 0 || c.left_clicked() != 0 {
            return false;
        }
        let panel = NkWindow::new(window).layout();
        panel != 0 && NkPanel::new(panel).flags() & WINDOW_ROM == 0
    }
}

unsafe fn move_by_keys(c: NkContext, e: NkTextEdit, f: &mut Field, text: &[u8], s: &mut Session) {
    let width = f.wrap.width();
    let keys = c.keys_ptr();
    // SAFETY: every key's record, whether it is down and its clicks, is inside `keys`.
    let record = |key: usize| unsafe { keys.add(key * 2).cast::<[i32; 2]>() };
    let pressed = |[down, clicks]: [i32; 2]| clicks > 1 || (down != 0 && clicks != 0);
    // Before its first drawing the field has no width, and no focus either.
    if width <= 0.0 || !ROW_KEYS.iter().any(|&(key, _)| pressed(unsafe { record(key).read_unaligned() })) {
        return;
    }
    let Some(font) = (unsafe { Font::read(c.style_font()) }) else {
        return;
    };
    f.wrap.fit(text, width, font.key(), font.measure());
    let shift = unsafe { record(KEY_SHIFT).read_unaligned()[0] } != 0;
    // With Ctrl, Home and End go to the start and the end of the whole text, as nuklear has them.
    let whole = raw_mods() & KMOD_CTRL != 0;
    let mut goal = f.goal.filter(|g| g.0 == s.caret.at).map(|g| g.1);
    let mut caret = s.caret;
    for (&(key, motion), taken) in ROW_KEYS.iter().zip(&mut s.taken) {
        let was = unsafe { record(key).read_unaligned() };
        if !pressed(was) || (whole && (key == KEY_HOME || key == KEY_END)) {
            continue;
        }
        (caret, goal) = f.wrap.step(motion, caret, shift, goal, font.measure());
        unsafe { record(key).write_unaligned([0, 0]) };
        *taken = Some(was);
    }
    if s.taken.iter().all(Option::is_none) {
        return;
    }
    f.goal = goal.map(|x| (caret.at, x));
    s.caret = caret;
    put_caret(e, caret);
    if let Some(b) = unsafe { RowBox::of(c, s.area, &font) } {
        b.show(e, f.wrap.row_of(caret.at));
    }
}

/// The field [`begin`] answered for has drawn and taken its input: gives the keys back, keeps a click on the row it hit,
/// and scrolls to a caret that typing moved.
///
/// # Safety
/// `ctx` is the `nk_context` of `begin`.
pub unsafe fn end(ctx: isize, s: &Session) {
    PASS.edit.store(0, Ordering::Release);
    let (c, e) = (NkContext::new(ctx), NkTextEdit::new(s.edit));
    for (&(key, _), taken) in ROW_KEYS.iter().zip(&s.taken) {
        if let Some(was) = taken {
            unsafe { c.keys_ptr().add(key * 2).cast::<[i32; 2]>().write_unaligned(*was) };
        }
    }
    let now = caret_of(e);
    let (held, clicked) = unsafe { (c.left_down() != 0, c.left_clicked() != 0) };
    let Some(text) = (unsafe { text_of(s.edit) }) else {
        return;
    };
    if unsafe { e.active() } == 0 || (now == s.caret && text.len() == s.len && !(held && clicked)) {
        return;
    }
    let (width, Some(font)) = (unsafe { (e.wrap_width(), Font::read(c.style_font())) }) else {
        return;
    };
    let Some(b) = (unsafe { RowBox::of(c, s.area, &font) }) else {
        return;
    };
    let mut st = state().lock();
    let Some(f) = st.field().filter(|_| width > 0.0) else {
        return;
    };
    f.wrap.fit(text, width, font.key(), font.measure());
    if !held {
        b.show(e, f.wrap.row_of(now.at));
        return;
    }
    let y = unsafe { *c.mouse_pos_ptr().add(1) } - b.top + s.scroll;
    if y < 0.0 {
        return;
    }
    let to = f.wrap.clicked((y / b.row) as usize, now.at);
    if to != now.at {
        put_caret(e, Caret { at: to, from: if clicked { to } else { now.from }, to });
    }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn on_clamp(
    font: isize,
    text: *mut u8,
    len: i32,
    space: f32,
    glyphs: *mut i32,
    width: *mut f32,
    seps: *mut u32,
    sep_count: i32,
) -> i32 {
    let edit = PASS.edit.load(Ordering::Acquire);
    if edit != 0
        && let Some(fits) = unsafe { row_left(edit, font, text as isize) }
    {
        // A text field reads neither of these.
        unsafe {
            if !glyphs.is_null() {
                *glyphs = fits;
            }
            if !width.is_null() {
                *width = space;
            }
        }
        return fits;
    }
    match unsafe { read_trampoline::<NkTextClampFn>(&CLAMP_ORIG) } {
        Some(orig) => unsafe { orig(font, text, len, space, glyphs, width, seps, sep_count) },
        None => len,
    }
}

/// How many bytes are left on the row that holds the byte at `at`, an address in the text of the field being drawn.
unsafe fn row_left(edit: isize, font: isize, at: isize) -> Option<i32> {
    let e = NkTextEdit::new(edit);
    let text = unsafe { text_of(edit) }?;
    let from = usize::try_from(at - unsafe { e.text().memory() }).ok().filter(|&i| i <= text.len())?;
    let width = unsafe { e.wrap_width() };
    if width <= 0.0 {
        return None;
    }
    let font = unsafe { Font::read(font) }?;
    let mut st = state().lock();
    let wrap = &mut st.field()?.wrap;
    // Every pass over the text starts at its first byte, and typing comes between two of them.
    if from == 0 || !wrap.suits(text.len(), width, font.key()) {
        wrap.fit(text, width, font.key(), font.measure());
    }
    Some((wrap.end_of_row_at(from) - from) as i32)
}
