//! Keys a server gives its NUI windows (`nui.<window id>.key.<chord>=<element id>`) and the one key press an element may
//! ask for (`capture.<id>=1`); the form is in `docs/ui-policy-contract.md`. A window's `Render` says which of the elements
//! its keys name it has, the flush how the windows lie, and a key press waits for the next `Render` of its window, which
//! queues the events of a left click. `managed/Services/Nui/NuiWindowKeys.cs` offers the key presses and clicks.
//!
//! A key or a mouse button is reported in one case alone: the next chord after a left click on an element a `capture.` key
//! names. That wait comes before everything that acts on a press: what handles input ahead of `ui_input` asks [`claims`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use cx_core::alloy::pass::gui as g;
use cx_core::framework::policy_store::RefusalKind;
use cx_core::nui::element_key::{ElementKeys, WINDOW_MARK, emptied, released};
use cx_core::nui::hit::{MAX_ID_NODES, MAX_WINDOWS, WIN_OUT_OF_PLAY};
use cx_core::nui::window_keys::{Chord, NAME_BYTES, is_modifier, same_window, split};

use crate::engine::engine_gen::views::{NkContext, NkWindow, Nui__JSON__IdNode, Nui__JSON__JsonWindow};
use crate::platform::clock::monotonic_ms;
use crate::platform::native::std_string_parts;
use crate::platform::sdl::{SDL_KEYDOWN, SDL_MOUSEBUTTONDOWN, SdlRawEvent};
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::knobs::KnobRef;
use crate::runtime::policy;
use crate::services::nui::hit_test::{self, WindowId};

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");

const MAX_KEYS: usize = 256;
const MAX_CAPTURES: usize = 256;
/// The longest window or element id a key may name, in bytes; `WindowId` holds no longer one.
const MAX_ID: usize = 64;
const MAX_CAPTURE_KEY: usize = 2 * MAX_ID + 1;
/// Presses waiting for their window to draw, and how long one waits.
const MAX_WAITING: usize = 8;
const WAIT_MS: u64 = 1000;
/// Without a flush for this long the NUI is not on screen: its keys rest, and nothing is laid over it.
pub(super) const HIDDEN_MS: u64 = 500;
const WIN_NAME_BYTES: usize = 64;
/// What a nuklear window's name has room for after the prefix, its closing NUL left out.
const ID_ROOM: usize = WIN_NAME_BYTES - 1 - g::JSON_PREFIX.len();
/// `NK_WINDOW_MINIMIZED`: only the title bar is drawn.
const WIN_MINIMIZED: u32 = 0x10000;
/// `NK_EDIT_MULTILINE` of a field's flags, and `NK_EDIT_ACTIVE` of what drawing it answers.
const EDIT_MULTILINE: u32 = 1 << 10;
const EDIT_ACTIVE: u32 = 1;

const FIELD_NONE: u8 = 0;
const FIELD_SINGLE: u8 = 1;
const FIELD_MULTI: u8 = 2;

/// What the input and render hooks read without the lock.
struct InputState {
    has_keys: AtomicBool,
    /// Is the key press being handled one the keyboard repeats?
    repeat: AtomicBool,
    /// The key taken last, until it comes up or another goes down: its repeats and the text it types go no further either.
    held: AtomicU32,
    /// Does an element wait for a key?
    waits: AtomicBool,
    /// The mouse button taken, until it comes up; 0 for none.
    button: AtomicU8,
    /// The field typed in: of the frame being built, and of the last whole one.
    field_now: AtomicU8,
    field: AtomicU8,
}

static INPUT: InputState = InputState {
    has_keys: AtomicBool::new(false),
    repeat: AtomicBool::new(false),
    held: AtomicU32::new(0),
    waits: AtomicBool::new(false),
    button: AtomicU8::new(0),
    field_now: AtomicU8::new(FIELD_NONE),
    field: AtomicU8::new(FIELD_NONE),
};

struct Key {
    window: Vec<u8>,
    chord: Chord,
    element: Vec<u8>,
    /// Its window drew this frame and has the element.
    found: bool,
    /// `found` of the last whole frame.
    live: bool,
    /// Its window's place from the back, 0 while it is not in play.
    z: u32,
}

/// A key press on its way to its window.
struct Press {
    window: Vec<u8>,
    element: Vec<u8>,
    at: u64,
    ready: bool,
}

/// The element waiting for a key.
struct Armed {
    window: Vec<u8>,
    element: Vec<u8>,
    rect: [f32; 4],
}

impl Armed {
    /// The answer to send: the window id, the element id, the chord and its code, NUL between them. Without a chord the
    /// last two are empty.
    fn answer(&self, chord: Option<Chord>) -> Vec<u8> {
        let mut name = [0; NAME_BYTES];
        let (len, code) = chord.map_or((0, String::new()), |c| (c.write(&mut name), format!("{}", c.code())));
        [&self.window[..], &self.element[..], &name[..len], code.as_bytes()].join(&0u8)
    }
}

struct WindowKeysState {
    epoch: i32,
    keys: Vec<Key>,
    waiting: Vec<Press>,
    drawn_at: u64,
    captures: Vec<(Vec<u8>, bool)>,
    capture_keys: ElementKeys,
    armed: Option<Armed>,
}

static STATE: LazyGlobal<SpinMutex<WindowKeysState>> = LazyGlobal::new();

fn state() -> &'static SpinMutex<WindowKeysState> {
    STATE.get_or_init(|| {
        SpinMutex::new(WindowKeysState {
            epoch: -1,
            keys: Vec::new(),
            waiting: Vec::new(),
            drawn_at: 0,
            captures: Vec::new(),
            capture_keys: ElementKeys::new(),
            armed: None,
        })
    })
}

impl WindowKeysState {
    /// Starts a wait, or ends it with `None`; the wait there was.
    fn arm(&mut self, next: Option<Armed>) -> Option<Armed> {
        INPUT.waits.store(next.is_some(), Ordering::Release);
        core::mem::replace(&mut self.armed, next)
    }

    /// Reads the window keys anew; what a kept key's window last showed stays with it.
    fn reload(&mut self) {
        let old = core::mem::take(&mut self.keys);
        let keys = &mut self.keys;
        let mut bad: Vec<(Vec<u8>, Vec<u8>, &'static str)> = Vec::new();
        policy::each_prop(|key, value| {
            let Some((window, chord)) = split(key) else {
                return;
            };
            let why = match Chord::parse(chord) {
                None => "not a key a window can take",
                Some(_) if window.len() > MAX_ID || value.len() > MAX_ID => "an id is over 64 bytes",
                Some(_) if keys.len() >= MAX_KEYS => "more than 256 window keys",
                Some(chord) => {
                    let was = old.iter().find(|k| k.chord == chord && k.window == window && k.element == value);
                    keys.push(Key {
                        window: window.to_vec(),
                        chord,
                        element: value.to_vec(),
                        found: false,
                        live: was.is_some_and(|k| k.live),
                        z: was.map_or(0, |k| k.z),
                    });
                    return;
                }
            };
            bad.push((key.to_vec(), value.to_vec(), why));
        });
        for (key, value, why) in bad {
            policy::refusal_add(RefusalKind::Window, &key, &value, why.as_bytes(), false);
        }
        if self.keys.is_empty() {
            self.waiting.clear();
        }
        INPUT.has_keys.store(!self.keys.is_empty(), Ordering::Release);
    }

    /// The captures changed: a wait whose element is not declared any more ends unanswered.
    fn captures_changed(&mut self) {
        self.capture_keys = ElementKeys::new();
        for (key, on) in &self.captures {
            self.capture_keys.add(key, u32::from(*on));
        }
        if let Some(a) = &self.armed
            && self.capture_keys.find(&a.window, &a.element) != Some(1)
        {
            self.arm(None);
        }
    }
}

/// A server window is about to draw: notes which of its keys' elements it has, and presses those a key asked for.
///
/// # Safety
/// `window` is zero or the live `JsonWindow` whose `Render` is running.
pub unsafe fn window_render(window: isize) {
    if window == 0 || !INPUT.has_keys.load(Ordering::Acquire) {
        return;
    }
    let name = unsafe { WindowId::read(window) };
    let id = name.as_bytes();
    let mut due: Vec<Vec<u8>> = Vec::new();
    {
        let mut st = state().lock();
        let WindowKeysState { keys, waiting, .. } = &mut *st;
        if id.is_empty() || !keys.iter().any(|k| k.window.eq_ignore_ascii_case(id)) {
            return;
        }
        let is_windows = cfg!(target_os = "windows");
        let head = unsafe { Nui__JSON__JsonWindow::new(window).ids_head() };
        let next = |node: isize| unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(node as usize))
        };
        // The map's list: ended by null on Linux, a ring through its head on Windows (`hit_test::resolve_id`).
        let end = if is_windows { head } else { 0 };
        let mut node = if is_windows && head != 0 { next(head) } else { head };
        let mut walked = 0;
        while node != 0 && node != end && walked < MAX_ID_NODES {
            let parts = unsafe { std_string_parts(Nui__JSON__IdNode::new(node).key_ptr().cast_const(), is_windows) };
            let len = parts.len as usize;
            if !parts.buf.is_null() && len > 0 && len <= MAX_ID {
                let element = unsafe { core::slice::from_raw_parts(parts.buf, len) };
                for k in keys.iter_mut().filter(|k| k.element == element && k.window.eq_ignore_ascii_case(id)) {
                    k.found = true;
                }
                for p in waiting.iter_mut().filter(|p| p.element == element && p.window.eq_ignore_ascii_case(id)) {
                    p.ready = true;
                }
            }
            node = next(node);
            walked += 1;
        }
        let mut i = 0;
        while i < waiting.len() {
            if waiting[i].ready {
                due.push(waiting.remove(i).element);
            } else {
                i += 1;
            }
        }
    }
    for element in &due {
        unsafe { super::cx_windows::press_element(window, element) };
    }
}

/// The frame is built: how the windows with keys lie, whether the waiting element's window is still there, and the keys
/// anew when the policy moved.
///
/// # Safety
/// `ctx` is zero or the live `nk_context`.
pub unsafe fn publish(ctx: isize) {
    INPUT.field.store(INPUT.field_now.swap(FIELD_NONE, Ordering::AcqRel), Ordering::Release);
    let epoch = policy::epoch();
    let mut st = state().lock();
    let st = &mut *st;
    if !st.keys.is_empty() || st.armed.is_some() {
        let now = monotonic_ms();
        st.drawn_at = now;
        st.waiting.retain(|p| now.saturating_sub(p.at) <= WAIT_MS);
        for k in &mut st.keys {
            k.live = core::mem::take(&mut k.found);
            k.z = 0;
        }
        let mut waits = false;
        if ctx != 0 {
            let c = NkContext::new(ctx);
            let seq = unsafe { c.seq() };
            let mut w = unsafe { c.window_begin() };
            let mut z = 0;
            while w != 0 && z < MAX_WINDOWS as u32 {
                z += 1;
                let win = NkWindow::new(w);
                let in_play = unsafe { win.seq() == seq && (win.flags() & (WIN_OUT_OF_PLAY | WIN_MINIMIZED)) == 0 };
                if in_play {
                    let name = unsafe { core::slice::from_raw_parts(win.name_ptr().cast_const(), WIN_NAME_BYTES) };
                    if let Some(id) = g::name_bytes(name).strip_prefix(g::JSON_PREFIX) {
                        for k in st.keys.iter_mut().filter(|k| same_window(id, &k.window, ID_ROOM)) {
                            k.z = z;
                        }
                        waits |= st.armed.as_ref().is_some_and(|a| same_window(id, &a.window, ID_ROOM));
                    }
                }
                w = unsafe { win.next() };
            }
        }
        if !waits || !K_ENABLED.bool_or(true) {
            st.arm(None);
        }
    }
    if st.epoch != epoch {
        st.epoch = epoch;
        st.reload();
    }
}

/// A text field drew with `flags` and answered `result`: when it is the one typed in, notes how many lines it takes.
#[inline]
pub fn note_edit(flags: u32, result: u32) {
    if result & EDIT_ACTIVE != 0 {
        let field = if flags & EDIT_MULTILINE != 0 { FIELD_MULTI } else { FIELD_SINGLE };
        INPUT.field_now.store(field, Ordering::Release);
    }
}

/// A key press is about to be handled; `repeat` when the keyboard repeats a held key.
#[inline]
pub fn note_key(repeat: bool) {
    INPUT.repeat.store(repeat, Ordering::Release);
    if !repeat {
        INPUT.held.store(0, Ordering::Release);
    }
}

/// A key came up.
#[inline]
pub fn note_key_up(sym: u32) {
    let _ = INPUT.held.compare_exchange(sym, 0, Ordering::AcqRel, Ordering::Acquire);
}

/// Is text the player types that of the key taken last, which goes no further?
#[inline]
pub fn takes_text() -> bool {
    INPUT.held.load(Ordering::Acquire) != 0
}

/// A mouse button came up: was its press the one taken? Then this goes no further either.
#[inline]
pub fn takes_release(button: u8) -> bool {
    button != 0 && INPUT.button.compare_exchange(button, 0, Ordering::AcqRel, Ordering::Acquire).is_ok()
}

/// Is an input event the press an element waits for, or a repeat of the key taken last? What handles input ahead of
/// `ui_input` passes such an event on untouched.
pub fn claims(ev: SdlRawEvent) -> bool {
    let waits = INPUT.waits.load(Ordering::Acquire);
    match unsafe { ev.ev_type() } {
        SDL_KEYDOWN => waits || unsafe { ev.repeat() != 0 && is_held(ev.sym_u()) },
        SDL_MOUSEBUTTONDOWN => waits && Chord::from_button(unsafe { ev.button() }, 0).is_some(),
        _ => false,
    }
}

fn is_held(sym: u32) -> bool {
    sym != 0 && INPUT.held.load(Ordering::Acquire) == sym
}

/// Offers a key press to the topmost window that declares its chord. `in_field` while a NUI text field has the focus.
/// True when the key is the window's and goes no further.
pub fn press(sym: u32, mods: i32, in_field: bool) -> bool {
    if !INPUT.has_keys.load(Ordering::Acquire) || !K_ENABLED.bool_or(true) {
        return false;
    }
    let Some(chord) = Chord::from_sdl(sym, mods) else {
        return false;
    };
    if in_field && !(chord.in_field() && INPUT.field.load(Ordering::Acquire) == FIELD_SINGLE) {
        return false;
    }
    let now = monotonic_ms();
    let mut st = state().lock();
    let WindowKeysState { keys, waiting, drawn_at, .. } = &mut *st;
    if now.saturating_sub(*drawn_at) > HIDDEN_MS {
        return false;
    }
    let Some(top) = keys.iter().filter(|k| k.chord == chord && k.z > 0).max_by_key(|k| k.z) else {
        return false;
    };
    if !top.live {
        return false;
    }
    if !INPUT.repeat.load(Ordering::Acquire) {
        INPUT.held.store(sym, Ordering::Release);
        if waiting.len() < MAX_WAITING {
            waiting.push(Press { window: top.window.clone(), element: top.element.clone(), at: now, ready: false });
        }
    }
    true
}

/// Sets `capture.<key>`; an empty value releases it, and under a closing `*` every key that starts so. The error is the
/// reason the line is refused.
pub fn capture_set(key: &[u8], value: &str) -> Result<(), String> {
    let mut st = state().lock();
    let at = st.captures.iter().position(|(k, _)| k.eq_ignore_ascii_case(key));
    let on = match value.trim() {
        "" => {
            let held = st.captures.len();
            st.captures.retain(|(k, _)| !emptied(key, k));
            if st.captures.len() != held {
                st.captures_changed();
            }
            return Ok(());
        }
        "1" => true,
        "0" => false,
        _ => return Err(String::from("not 1 or 0")),
    };
    let id = match key.iter().position(|&b| b == WINDOW_MARK) {
        Some(0) => &[][..],
        Some(at) => &key[at + 1..],
        None => key,
    };
    if id.is_empty() {
        return Err(String::from("no element id"));
    }
    if key.len() > MAX_CAPTURE_KEY {
        return Err(format!("key over {MAX_CAPTURE_KEY} bytes"));
    }
    match at {
        Some(at) => st.captures[at].1 = on,
        None if st.captures.len() >= MAX_CAPTURES => return Err(format!("more than {MAX_CAPTURES} capture keys")),
        None => st.captures.push((key.to_vec(), on)),
    }
    st.captures_changed();
    Ok(())
}

/// Releases every `capture.` key that starts with `prefix`.
pub fn capture_release(prefix: &[u8]) {
    let mut st = state().lock();
    st.captures.retain(|(k, _)| !released(b"capture.", k, prefix));
    st.captures_changed();
}

pub fn capture_count() -> usize {
    state().lock().captures.len()
}

/// A mouse button went down; `on_nui` for the left one on a server window. On a declared element the wait for one key
/// starts. Anywhere else a wait ends: the answer to send, as [`capture_key`] gives it, without a chord.
pub fn capture_click(on_nui: bool) -> Option<Vec<u8>> {
    let hit = if on_nui && K_ENABLED.bool_or(true) { hit_test::try_get() } else { None };
    let window = hit.as_ref().map_or(WindowId::none(), |h| hit_test::window_id_of(h.window));
    let window = window.as_bytes();
    let mut st = state().lock();
    let Some(h) = &hit else {
        return st.arm(None).map(|a| a.answer(None));
    };
    let element = &h.token_bytes[..(h.token_len.max(0) as usize).min(h.token_bytes.len())];
    let declared = !window.is_empty() && st.capture_keys.find(window, element) == Some(1);
    if declared && st.armed.as_ref().is_some_and(|a| a.window == window && a.element == element) {
        return None;
    }
    let next = declared.then(|| Armed { window: window.to_vec(), element: element.to_vec(), rect: [h.x, h.y, h.w, h.h] });
    st.arm(next).map(|a| a.answer(None))
}

/// The window lost the keyboard, or something else needs it: a wait ends, with its answer to send.
pub fn capture_cancel() -> Option<Vec<u8>> {
    INPUT.held.store(0, Ordering::Release);
    INPUT.button.store(0, Ordering::Release);
    state().lock().arm(None).map(|a| a.answer(None))
}

/// What [`capture_key`] or [`capture_button`] did with a press.
pub enum Taken {
    No,
    /// The press goes no further, and nothing is sent.
    Swallowed,
    /// The press goes no further; send the answer: the window id, the element id, the chord and its code, NUL between them.
    Answer(Vec<u8>),
}

/// Offers a key press to the element waiting for one, if any. Plain escape answers without a chord. A key that only
/// modifies another goes on, and so does the wait. One SDL has no code for is swallowed, as nothing could match it later.
pub fn capture_key(sym: u32, mods: i32) -> Taken {
    let repeat = INPUT.repeat.load(Ordering::Acquire);
    if repeat && is_held(sym) {
        return Taken::Swallowed;
    }
    let mut st = state().lock();
    if st.armed.is_none() || is_modifier(sym) {
        return Taken::No;
    }
    if repeat {
        return Taken::Swallowed;
    }
    INPUT.held.store(sym, Ordering::Release);
    let Some(chord) = Chord::from_sdl(sym, mods) else {
        return Taken::Swallowed;
    };
    match st.arm(None) {
        Some(a) => Taken::Answer(a.answer((!chord.is_escape()).then_some(chord))),
        None => Taken::No,
    }
}

/// Offers the press of a mouse button to the element waiting for a key, if any. The two buttons that click are not taken.
pub fn capture_button(button: u8, mods: i32) -> Taken {
    let Some(chord) = Chord::from_button(button, mods) else {
        return Taken::No;
    };
    match state().lock().arm(None) {
        Some(a) => {
            INPUT.button.store(button, Ordering::Release);
            Taken::Answer(a.answer(Some(chord)))
        }
        None => Taken::No,
    }
}

/// The box of the element waiting for a key, `x, y, w, h` in screen pixels.
pub fn capture_box() -> Option<[f32; 4]> {
    state().lock().armed.as_ref().map(|a| a.rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests share the one state.
    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    /// Declares `element` and starts its wait, as a click on it does.
    fn wait_for_key(element: &[u8]) {
        capture_set(element, "1").unwrap();
        let next = Armed { window: b"wk-win".to_vec(), element: element.to_vec(), rect: [0.0; 4] };
        state().lock().arm(Some(next));
        note_key(false);
    }

    fn sent(t: Taken) -> Option<Vec<u8>> {
        match t {
            Taken::Answer(a) => Some(a),
            _ => None,
        }
    }

    #[test]
    fn a_wait_ends_with_the_first_key_that_is_no_modifier() {
        let _serial = TEST_LOCK.lock();
        wait_for_key(b"wk-key");
        assert!(matches!(capture_key(0x4000_00E0, 0x0040), Taken::No), "Ctrl alone goes on");
        assert!(matches!(capture_key(0, 0), Taken::Swallowed), "a key without a code is swallowed");
        assert_eq!(sent(capture_key(0x4000_003E, 0x0040)), Some(b"wk-win\0wk-key\0ctrl+f5\01107296318".to_vec()));
        assert!(takes_text(), "the text of the key goes no further");
        note_key(true);
        assert!(matches!(capture_key(0x4000_003E, 0x0040), Taken::Swallowed), "nor do its repeats");
        note_key_up(0x4000_003E);
        assert!(!takes_text());
        note_key(false);
        assert!(matches!(capture_key(b'q' as u32, 0), Taken::No), "one key is asked for");

        wait_for_key(b"wk-key");
        assert_eq!(sent(capture_key(0x1B, 0)), Some(b"wk-win\0wk-key\0\0".to_vec()), "plain escape cancels");
        wait_for_key(b"wk-key");
        assert_eq!(sent(capture_key(0x1B, 0x0001)), Some(b"wk-win\0wk-key\0shift+escape\067108891".to_vec()));
        note_key(false);
        capture_release(b"capture.wk-key");
    }

    #[test]
    fn a_wait_takes_a_button_that_does_not_click_and_its_release() {
        let _serial = TEST_LOCK.lock();
        wait_for_key(b"wk-btn");
        assert!(matches!(capture_button(1, 0), Taken::No) && matches!(capture_button(3, 0), Taken::No));
        assert_eq!(sent(capture_button(4, 0x0200)), Some(b"wk-win\0wk-btn\0alt+mouse4\0402653188".to_vec()));
        assert!(!takes_release(5) && takes_release(4) && !takes_release(4));
        assert!(matches!(capture_button(4, 0), Taken::No));
        capture_release(b"capture.wk-btn");
    }

    #[test]
    fn a_capture_line_is_checked_and_released() {
        let _serial = TEST_LOCK.lock();
        assert_eq!(capture_set(b"wk-a", "yes"), Err(String::from("not 1 or 0")));
        assert_eq!(capture_set(b"wk-win!", "1"), Err(String::from("no element id")));
        assert_eq!(capture_set(b"wk-a*", "1"), Ok(()));
        assert_eq!(capture_set(b"wk-win!wk-ab", "0"), Ok(()));
        {
            let st = state().lock();
            assert_eq!(st.capture_keys.find(b"wk-other", b"wk-ab"), Some(1));
            assert_eq!(st.capture_keys.find(b"wk-win", b"wk-ab"), Some(0), "a window's own key comes first");
        }
        assert_eq!(capture_set(b"wk-abc", "1"), Ok(()));
        assert_eq!(capture_set(b"wk-a*", ""), Ok(()));
        {
            let st = state().lock();
            assert_eq!(st.capture_keys.find(b"wk-other", b"wk-abc"), None, "a prefix takes the keys under it along");
            assert_eq!(st.capture_keys.find(b"wk-win", b"wk-ab"), Some(0), "but not those of a window");
        }
        assert_eq!(capture_set(b"wk-a*", "1"), Ok(()));
        capture_release(b"capture.wk-");
        assert_eq!(state().lock().capture_keys.find(b"wk-other", b"wk-ab"), None);
    }

    #[test]
    fn an_answer_names_the_window_the_element_and_the_chord() {
        let a = Armed { window: b"opts".to_vec(), element: b"bind_1".to_vec(), rect: [0.0; 4] };
        assert_eq!(a.answer(Chord::parse(b"ctrl+q")), b"opts\0bind_1\0ctrl+q\033554545");
        assert_eq!(a.answer(None), b"opts\0bind_1\0\0");
    }
}
