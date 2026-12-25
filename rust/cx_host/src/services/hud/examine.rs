//! Examine panels read out and closed, for `managed/Services/Examine/` to show in its own windows.
//!
//! The client's panels stay the parser of the server's messages: each one opens, is filled by the client's own code
//! and is read line by line, so every kind of examine and every line in it arrives as the stock panel would show it.
//! The panel itself is hidden from the moment it activates and closed as soon as it is read.
//!
//! A panel is never closed inside `Activate`: closing frees it, and whoever opened it goes on to fill it.

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use cx_core::camera::tab_target::{TYPE_CREATURE, TYPE_DOOR, TYPE_ITEM, TYPE_PLACEABLE};
use cx_core::services::examine::{
    KIND_CREATURE, KIND_DOOR, KIND_FEAT, KIND_ITEM, KIND_PLACEABLE, KIND_SPELL, KIND_TRAP, SECTION_BODY,
    SECTION_EFFECT, copy_text, item_section, kind_of_minor,
};

use crate::engine::engine_gen::fns::{
    self, ExamineAddEffectsFn, ExaminePopupMessageFn, ExamineSortPropertiesFn, ModalPanelActivateFn,
};
use crate::engine::engine_gen::views::{
    CAurString, CClientExoApp, CFeatInfoPanel, CGuiExamineItem, CGuiExaminePanel, CGuiModalPanel, CNWCObject,
    CSpellInfoPanel,
};
use crate::engine::engine_gen::SymId;
use crate::platform::native::{c_chars, fixed_text_bytes};
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::hud::effects::effect_icon;
use crate::services::{
    live_exo_app, read_trampoline, require_classes, require_syms, store_opt_fn, store_trampoline,
};

/// The panel's text and everything read with it.
pub const SNAP_FULL: u8 = 0;
/// The player asked and the server has not answered: a name and nothing else.
pub const SNAP_WAITING: u8 = 1;
/// The server refused the examine.
pub const SNAP_REFUSED: u8 = 2;

/// Longest line read, in bytes.
const MAX_LINE: usize = 1 << 16;
/// Most lines read off one panel.
const MAX_LINES: i32 = 4096;
/// A vtable symbol names the table's start on Linux, two words before what an object points at.
const VTABLE_SKEW: isize = if cfg!(target_os = "windows") { 0 } else { 0x10 };
/// The `FramePhase::Start` place the sweep runs at.
const PHASE_START: usize = 0;
const FRAME_PRIORITY: i32 = 50;

/// One line of the panel, without its newline.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ExamineRow {
    pub start: u32,
    pub len: u32,
    pub section: u8,
    pub _pad: [u8; 3],
    /// The effect's icon, NUL-padded; empty for a line without one.
    pub icon: [u8; 16],
}

/// What one panel said, valid during the callback. Text is in the engine's codepage.
#[repr(C)]
pub struct ExamineSnap {
    pub kind: u8,
    pub state: u8,
    pub can_identify: u8,
    pub _pad: u8,
    /// The examined object; 0 for a spell or a feat.
    pub oid: u32,
    pub text: *const u8,
    pub text_len: u32,
    pub row_count: u32,
    pub rows: *const ExamineRow,
    pub name: *const u8,
    pub name_len: u32,
    /// A spell's or feat's icon, NUL-padded.
    pub icon: [u8; 16],
    pub _pad2: u32,
}

/// Whether CX's windows can take an examine now.
pub type CanTakeCb = unsafe extern "C" fn() -> u8;
pub type SnapCb = unsafe extern "C" fn(snap: *const ExamineSnap);

/// A panel hidden and not yet closed.
#[derive(Copy, Clone, Eq, PartialEq)]
struct Pending {
    panel: isize,
    /// The examine panel's text is still to come; a spell's or feat's was read as it opened.
    unread: bool,
}

struct ExamineState {
    pending: Vec<Pending>,
    /// The last stock panel left on screen, to copy from; it may be gone.
    stock: isize,
    /// The line the item's properties start at, while its message is handled.
    properties_at: usize,
    /// Lines that are effects, with their effecticons.2da row.
    effects: Vec<(usize, u16)>,
}

static STATE: LazyGlobal<SpinMutex<ExamineState>> = LazyGlobal::new();

fn state() -> &'static SpinMutex<ExamineState> {
    STATE.get_or_init(|| {
        SpinMutex::new(ExamineState { pending: Vec::new(), stock: 0, properties_at: usize::MAX, effects: Vec::new() })
    })
}

static K_ENABLED: KnobRef = KnobRef::new(b"examine.enabled");

static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GUI_MAN_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CURRENT_PANEL_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static VT_SPELL_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static VT_FEAT_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static ORIG_ACTIVATE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_POPUP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_EFFECTS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_SORT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CB_CAN_TAKE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_SNAP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

const REQUIRED_SYMS: &[SymId] = &[
    SymId::AppManager,
    SymId::GuiMan,
    SymId::GetNWCMessage,
    SymId::GuiPanelHide,
    SymId::GuiManFindInActivePanels,
    SymId::ExamineCurrentPanel,
    SymId::ExaminePopupMessage,
    SymId::ExamineAddEffects,
    SymId::ExamineSortProperties,
    SymId::ModalPanelActivate,
    SymId::SendInputExamine,
    SymId::SendStoreIdentify,
    SymId::VtSpellInfoPanel,
    SymId::VtFeatInfoPanel,
];

const REQUIRED_CLASSES: &[&str] = &[
    "CGuiModalPanel",
    "CGuiExaminePanel",
    "CGuiExamineItem",
    "CSpellInfoPanel",
    "CFeatInfoPanel",
    "CGuiLabel",
    "CGuiEdit",
    "CAurString",
    "CNWSpell",
];

/// Install the examine hooks. Without them the stock panels stay as they are.
pub fn init(ctx: &mut HostContext<'_>, can_take: Option<CanTakeCb>, snap: Option<SnapCb>) -> bool {
    if can_take.is_none() || snap.is_none() {
        return false;
    }
    if !require_syms(ctx, REQUIRED_SYMS, "Examine") || !require_classes(ctx, REQUIRED_CLASSES, "Examine") {
        return false;
    }
    store_opt_fn(&CB_CAN_TAKE, can_take);
    store_opt_fn(&CB_SNAP, snap);
    for (slot, id) in [
        (&APP_MANAGER_SYM, SymId::AppManager),
        (&GUI_MAN_SYM, SymId::GuiMan),
        (&CURRENT_PANEL_SYM, SymId::ExamineCurrentPanel),
        (&VT_SPELL_SYM, SymId::VtSpellInfoPanel),
        (&VT_FEAT_SYM, SymId::VtFeatInfoPanel),
    ] {
        let at = ctx.symbols.resolve(ctx.builds, id);
        slot.store(core::ptr::with_exposed_provenance_mut(at as usize), Ordering::Release);
    }
    // The sweep first: a hidden panel nothing closes would hold the client's modal lock.
    if !ctx.frames.register_native(PHASE_START, FRAME_PRIORITY, on_frame, 0, "Examine") {
        ctx.log.always("Examine: the frame callback did not register -- standing down");
        return false;
    }
    let mut install = |slot: &AtomicPtr<c_void>, id: SymId, hook: *const ()| {
        store_trampoline(slot, ctx.hooks.install_sym(id, hook as usize as isize))
    };
    let ok = install(&ORIG_EFFECTS, SymId::ExamineAddEffects, on_add_effects as *const ())
        && install(&ORIG_SORT, SymId::ExamineSortProperties, on_sort_properties as *const ())
        && install(&ORIG_POPUP, SymId::ExaminePopupMessage, on_popup_message as *const ())
        // Last: the only one that hides a panel, so a failed install before it changes nothing on screen.
        && install(&ORIG_ACTIVATE, SymId::ModalPanelActivate, on_activate as *const ());
    if ok {
        ctx.log.info("Examine: armed (stock examine panels read into CX windows)");
    } else {
        ctx.log.always("Examine: a hook did not install -- the stock examine panels stay");
    }
    ok
}

#[inline]
fn symbol_value(slot: &AtomicPtr<c_void>) -> isize {
    let p = slot.load(Ordering::Acquire).cast::<isize>();
    // SAFETY: the resolved address of an engine pointer global.
    if p.is_null() { 0 } else { unsafe { p.read_volatile() } }
}

fn current_panel() -> isize {
    symbol_value(&CURRENT_PANEL_SYM)
}

fn is_class(panel: isize, vtable: &AtomicPtr<c_void>) -> bool {
    let table = vtable.load(Ordering::Acquire);
    // SAFETY: a live engine object starts with its vtable pointer.
    !table.is_null()
        && unsafe { *core::ptr::with_exposed_provenance::<isize>(panel as usize) } == table.expose_provenance() as isize + VTABLE_SKEW
}

unsafe extern "C" fn on_activate(panel: isize) {
    // SAFETY: the trampoline of this hook's own target.
    if let Some(orig) = unsafe { read_trampoline::<ModalPanelActivateFn>(&ORIG_ACTIVATE) } {
        unsafe { orig(panel) };
    }
    if panel == 0 {
        return;
    }
    let examine = panel == current_panel();
    let spell = !examine && is_class(panel, &VT_SPELL_SYM);
    let feat = !examine && !spell && is_class(panel, &VT_FEAT_SYM);
    if !examine && !spell && !feat {
        return;
    }
    // SAFETY: registered managed callback.
    let take = K_ENABLED.bool_or(true)
        && unsafe { read_trampoline::<CanTakeCb>(&CB_CAN_TAKE) }.is_some_and(|f| unsafe { f() } != 0);
    let Some(hide) = fns::gui_panel_hide().filter(|_| take) else {
        state().lock().stock = panel;
        return;
    };
    // SAFETY: `panel` is active and its layout is loaded, so its embedded text objects exist.
    unsafe {
        if examine {
            let text = CGuiExaminePanel::new(panel).description().string();
            if !text.is_null() {
                text.set_text_wrapping(0);
            }
        } else if spell {
            read_spell(CSpellInfoPanel::new(panel));
        } else {
            read_feat(CFeatInfoPanel::new(panel));
        }
        hide(panel);
    }
    let mut st = state().lock();
    st.pending.retain(|p| p.panel != panel);
    st.pending.push(Pending { panel, unread: examine });
}

unsafe extern "C" fn on_popup_message(msg: isize, minor: u8) -> i32 {
    {
        let mut st = state().lock();
        st.properties_at = usize::MAX;
        st.effects.clear();
    }
    // SAFETY: the trampoline of this hook's own target.
    let Some(orig) = (unsafe { read_trampoline::<ExaminePopupMessageFn>(&ORIG_POPUP) }) else {
        return 0;
    };
    let handled = unsafe { orig(msg, minor) };
    let Some(kind) = kind_of_minor(minor) else {
        return handled;
    };
    let panel = current_panel();
    if panel == 0 {
        // The client closes the panel itself when the server says there is nothing to examine.
        if K_ENABLED.bool_or(true) {
            send(kind, SNAP_REFUSED, 0, &[], &Text::default(), [0; 16], false);
        }
        return handled;
    }
    // A panel this service did not hide is the stock panel's own.
    if !take_pending(panel) {
        return handled;
    }
    // SAFETY: the client's current panel, alive until the close below.
    unsafe {
        read_examine(CGuiExaminePanel::new(panel), kind, SNAP_FULL);
        close(panel);
    }
    handled
}

unsafe extern "C" fn on_add_effects(panel: isize, icons: *mut u16, count: u16) {
    // SAFETY: the trampoline of this hook's own target.
    let Some(orig) = (unsafe { read_trampoline::<ExamineAddEffectsFn>(&ORIG_EFFECTS) }) else {
        return;
    };
    if !is_pending(panel) || icons.is_null() {
        unsafe { orig(panel, icons, count) };
        return;
    }
    // One at a time: the client skips an effect without an icon or a name, and only the line count tells.
    for i in 0..usize::from(count) {
        // SAFETY: `icons` holds `count` ids; the panel is alive while its message is handled.
        unsafe {
            let before = line_count(panel);
            let id = icons.add(i).read_unaligned();
            orig(panel, icons.add(i), 1);
            let after = line_count(panel);
            if after > before {
                state().lock().effects.push((after - 1, id));
            }
        }
    }
}

unsafe extern "C" fn on_sort_properties(panel: isize) {
    if is_pending(panel) {
        // SAFETY: the panel is alive while its message is handled.
        let at = unsafe { line_count(panel) };
        state().lock().properties_at = at;
    }
    // SAFETY: the trampoline of this hook's own target.
    if let Some(orig) = unsafe { read_trampoline::<ExamineSortPropertiesFn>(&ORIG_SORT) } {
        unsafe { orig(panel) };
    }
}

/// Close what was hidden: a spell or feat panel, already read, and an examine panel whose answer is still to come --
/// the client opens another when it arrives.
unsafe extern "C" fn on_frame(_ctx: usize) {
    let Some(mut st) = state().try_lock() else {
        return;
    };
    let Some(p) = st.pending.pop() else {
        return;
    };
    let rest = core::mem::take(&mut st.pending);
    drop(st);
    for p in rest.into_iter().chain(core::iter::once(p)) {
        if !is_active(p.panel) {
            continue;
        }
        // SAFETY: active panels are alive.
        unsafe {
            if p.unread && p.panel == current_panel() {
                let panel = CGuiExaminePanel::new(p.panel);
                read_examine(panel, kind_of_object(panel.object_id()), SNAP_WAITING);
            }
            close(p.panel);
        }
    }
}

/// The kind of examine an object gets, before the server's answer says.
fn kind_of_object(oid: u32) -> u8 {
    // SAFETY: the client looks the id up and answers null for one it does not have.
    let object = unsafe { live_exo_app(&APP_MANAGER_SYM) };
    if object == 0 {
        return KIND_TRAP;
    }
    match unsafe { CClientExoApp::new(object).get_game_object(oid) } {
        Some(o) if !o.is_null() => match unsafe { CNWCObject::new(o.ptr).r#type() } {
            TYPE_ITEM => KIND_ITEM,
            TYPE_CREATURE => KIND_CREATURE,
            TYPE_PLACEABLE => KIND_PLACEABLE,
            TYPE_DOOR => KIND_DOOR,
            _ => KIND_TRAP,
        },
        _ => KIND_TRAP,
    }
}

/// Whether a stock examine, spell or feat panel is on screen.
pub fn stock_up() -> bool {
    let panel = state().lock().stock;
    panel != 0 && is_active(panel)
}

/// The stock examine, spell or feat panel on screen as plain text, its name first, in the engine's codepage. Empty
/// when none is open.
pub fn stock_text() -> Vec<u8> {
    let panel = state().lock().stock;
    if panel == 0 || !is_active(panel) {
        return Vec::new();
    }
    // SAFETY: an active panel is alive, and its class is asked before its fields are read.
    unsafe {
        let (name, text) = if panel == current_panel() {
            let p = CGuiExaminePanel::new(panel);
            (p.name().string(), p.description().string())
        } else if is_class(panel, &VT_SPELL_SYM) {
            let p = CSpellInfoPanel::new(panel);
            (p.title().string(), p.text().string())
        } else if is_class(panel, &VT_FEAT_SYM) {
            let p = CFeatInfoPanel::new(panel);
            (p.title().string(), p.text().string())
        } else {
            return Vec::new();
        };
        let mut out = copy_all(name);
        out.push(b'\n');
        out.extend(copy_all(text));
        out
    }
}

unsafe fn copy_all(text: CAurString) -> Vec<u8> {
    if text.is_null() {
        return Vec::new();
    }
    let count = unsafe { text.get_text_line_count() }.min(MAX_LINES);
    let lines: Vec<&[u8]> = (0..count).map(|i| unsafe { line(text, i) }).collect();
    copy_text(&lines, 0, lines.iter().map(|l| l.len()).sum())
}

fn is_pending(panel: isize) -> bool {
    state().lock().pending.iter().any(|p| p.panel == panel)
}

fn take_pending(panel: isize) -> bool {
    let mut st = state().lock();
    let before = st.pending.len();
    st.pending.retain(|p| p.panel != panel);
    st.pending.len() != before
}

/// Whether the panel is still the client's: Esc may have closed and freed it since.
fn is_active(panel: isize) -> bool {
    let gui = symbol_value(&GUI_MAN_SYM);
    // SAFETY: the client compares the pointer with its active list and reads nothing through it.
    gui != 0 && fns::gui_man_find_in_active_panels().is_some_and(|f| unsafe { f(gui, panel) } != 0)
}

/// The panel's own Esc, which frees it the way its class needs.
unsafe fn close(panel: isize) {
    let _ = unsafe { CGuiModalPanel::new(panel).handle_modal_esc_key() };
}

unsafe fn line_count(panel: isize) -> usize {
    let text = unsafe { CGuiExaminePanel::new(panel).description().string() };
    if text.is_null() { 0 } else { usize::try_from(unsafe { text.get_text_line_count() }).unwrap_or(0) }
}

unsafe fn line<'a>(text: CAurString, i: i32) -> &'a [u8] {
    let p = unsafe { text.get_text_line(i) };
    unsafe { c_chars(core::ptr::with_exposed_provenance(p as usize), MAX_LINE) }.0
}

/// Every line of `text` in one run: how the client holds one string it wrapped.
unsafe fn joined(text: CAurString) -> Vec<u8> {
    let mut out = Vec::new();
    if !text.is_null() {
        for i in 0..unsafe { text.get_text_line_count() }.min(MAX_LINES) {
            out.extend_from_slice(unsafe { line(text, i) });
        }
    }
    out
}

#[derive(Default)]
struct Text {
    bytes: Vec<u8>,
    rows: Vec<ExamineRow>,
}

impl Text {
    /// Add one line the client added, a row for each line of text in it.
    fn add(&mut self, added: &[u8], section: u8, icon: [u8; 16]) {
        let added = added.strip_suffix(b"\n").unwrap_or(added);
        for (i, part) in added.split(|&b| b == b'\n').enumerate() {
            let part = part.strip_suffix(b"\r").unwrap_or(part);
            self.rows.push(ExamineRow {
                start: self.bytes.len() as u32,
                len: part.len() as u32,
                section,
                _pad: [0; 3],
                icon: if i == 0 { icon } else { [0; 16] },
            });
            self.bytes.extend_from_slice(part);
        }
    }
}

unsafe fn read_examine(panel: CGuiExaminePanel, kind: u8, state_of: u8) {
    let (properties_at, effects) = {
        let mut st = state().lock();
        (st.properties_at, core::mem::take(&mut st.effects))
    };
    let mut text = Text::default();
    let lines = unsafe { panel.description().string() };
    if state_of == SNAP_FULL && !lines.is_null() {
        for i in 0..unsafe { lines.get_text_line_count() }.min(MAX_LINES) {
            let at = i as usize;
            let effect = effects.iter().find(|e| e.0 == at);
            let section = match effect {
                Some(_) => SECTION_EFFECT,
                None if kind == KIND_ITEM => item_section(at, properties_at),
                None => SECTION_BODY,
            };
            let icon = effect.map_or([0; 16], |e| effect_icon(u32::from(e.1)));
            text.add(unsafe { line(lines, i) }, section, icon);
        }
    }
    let name = unsafe { joined(panel.name().string()) };
    let can_identify = kind == KIND_ITEM
        && state_of == SNAP_FULL
        && unsafe { CGuiExamineItem::new(panel.ptr).can_identify() } != 0;
    send(kind, state_of, unsafe { panel.object_id() }, &name, &text, [0; 16], can_identify);
}

unsafe fn read_spell(panel: CSpellInfoPanel) {
    let mut text = Text::default();
    text.add(&unsafe { joined(panel.text().string()) }, SECTION_BODY, [0; 16]);
    let spell = unsafe { panel.spell() };
    let icon = if spell.is_null() { [0; 16] } else { unsafe { *spell.icon_res_ref_ptr().cast::<[u8; 16]>() } };
    send(KIND_SPELL, SNAP_FULL, 0, &unsafe { joined(panel.title().string()) }, &text, icon, false);
}

unsafe fn read_feat(panel: CFeatInfoPanel) {
    let mut text = Text::default();
    text.add(&unsafe { joined(panel.text().string()) }, SECTION_BODY, [0; 16]);
    let icon = unsafe { *panel.icon_ptr().cast::<[u8; 16]>() };
    send(KIND_FEAT, SNAP_FULL, 0, &unsafe { joined(panel.title().string()) }, &text, icon, false);
}

fn send(kind: u8, state_of: u8, oid: u32, name: &[u8], text: &Text, icon: [u8; 16], can_identify: bool) {
    let snap = ExamineSnap {
        kind,
        state: state_of,
        can_identify: u8::from(can_identify),
        _pad: 0,
        oid,
        text: text.bytes.as_ptr(),
        text_len: text.bytes.len() as u32,
        row_count: text.rows.len() as u32,
        rows: text.rows.as_ptr(),
        name: name.as_ptr(),
        name_len: name.len() as u32,
        icon: clean_icon(icon),
        _pad2: 0,
    };
    // SAFETY: registered managed callback; it copies what it keeps before returning.
    if let Some(cb) = unsafe { read_trampoline::<SnapCb>(&CB_SNAP) } {
        unsafe { cb(&snap) };
    }
}

/// A resref with what follows its end cleared.
fn clean_icon(raw: [u8; 16]) -> [u8; 16] {
    let mut out = [0u8; 16];
    let name = fixed_text_bytes(&raw);
    out[..name.len()].copy_from_slice(name);
    out
}

fn message() -> isize {
    // SAFETY: the resolved app global; the message object lives as long as the app.
    let app = unsafe { live_exo_app(&APP_MANAGER_SYM) };
    if app == 0 { 0 } else { fns::get_nwc_message().map_or(0, |f| unsafe { f(app) }) }
}

/// Ask the server to examine `oid`, as every examine in the client does.
fn request(oid: u32) -> bool {
    let msg = message();
    match fns::send_input_examine() {
        Some(f) if msg != 0 => {
            // SAFETY: live message object.
            unsafe { f(msg, oid) };
            true
        }
        _ => false,
    }
}

/// The item panel's Identify button: ask the store to identify, then examine again to see the result.
pub fn identify(oid: u32) -> bool {
    let msg = message();
    match fns::send_store_identify() {
        Some(f) if msg != 0 => {
            // SAFETY: live message object.
            unsafe { f(msg, oid) };
            request(oid)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_the_client_added_is_one_row_for_each_line_of_text() {
        let mut t = Text::default();
        let icon = *b"ief_haste\0\0\0\0\0\0\0";
        t.add(b"One\r\n\nThree\n", SECTION_BODY, icon);
        t.add(b"", SECTION_BODY, [0; 16]);
        let rows: Vec<&[u8]> = t.rows.iter().map(|r| &t.bytes[r.start as usize..(r.start + r.len) as usize]).collect();
        assert_eq!(rows, [&b"One"[..], b"", b"Three", b""]);
        assert_eq!(t.rows[0].icon, icon);
        assert_eq!(t.rows[2].icon, [0; 16], "the icon stands by the first line only");
    }

    #[test]
    fn an_icon_name_ends_at_its_first_nul() {
        assert_eq!(clean_icon(*b"is_bless\0junkjun"), *b"is_bless\0\0\0\0\0\0\0\0");
        assert_eq!(clean_icon(*b"sixteen_letters_"), *b"sixteen_letters_");
    }
}
