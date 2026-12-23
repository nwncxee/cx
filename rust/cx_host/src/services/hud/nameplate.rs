//! Pure-Rust overhead nameplate, chat bubble, and damage-band word hooks plus
//! engine object/camera/viewport/portrait memory reads
//! (`managed/Services/Nameplate/BandWords.cs`, `NameplateService.cs`, `NameplateNative.cs`).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::services::nameplate::{
    BAND_WORDS_MAX_ROWS, BandGenTracker, TYPE_CREATURE, TYPE_ITEM, TYPE_PLACEABLE, decay,
    effective_bubble_mode, mode_has_bubbles, restore_bubble_mode, should_dismiss_bubbles_on_hilite,
};

use crate::engine::abi::Vec3;
use crate::engine::builds;
use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{
    CreatureShowFeedbackBubbleTextFn, HandleServerToPlayerChatFn, HiliteAreaObjectsFn,
    ItemShowFeedbackBubbleTextFn, PlaceableShowFeedbackBubbleTextFn, RulesReloadAllFn,
    SetChatBubbleModeFn, SetPopUpBubbleTextFn, TlkClearOverridesFn, TlkCloseFileAlternateFn,
    TlkOpenFileAlternateFn, TlkReloadFn, TlkSetOverrideFn,
};
use crate::engine::engine_gen::views::{
    C2DA, CClientExoApp, CGuiInGamePopUpBubble, CNWCCreature, CNWCModule, CNWCObject,
    CNWCPlaceable, CNWRules, CTwoDimArrays, Camera,
};
use crate::runtime::knobs::KnobRef;
use crate::platform::native::{MAX_EXO_LEN, read_exo_bytes};
use crate::runtime::service::HostContext;
use crate::services::{live_exo_app, live_internal, live_module, read_slot, read_trampoline, require_classes, require_syms, store_opt_fn, store_trampoline};
use crate::engine::symbols;

/// Priority for the chained `HandleServerToPlayerChat` latch (`NameplateService.ChatLatchPriority`).
pub const CHAT_LATCH_PRIORITY: i32 = 20;

/// Portrait size byte for plates (`NameplateNative.PortraitSizePlate`: 3 = MEDIUM 64x100).
pub const PORTRAIT_SIZE_PLATE: u8 = 3;

/// Longest override payload copied from `CNWCObject` (`NameplateNative.MaxOverrideLen`).
pub const MAX_OVERRIDE_LEN: usize = 1024;

/// Longest name copied from stats / placeable (`NameplateNative.MaxNameLen`).
pub const MAX_NAME_LEN: usize = 256;

/// Managed callback recording a plate candidate (`_table.Note(self, type)`).
pub type NotePlateCb = unsafe extern "C" fn(obj: isize, obj_type: u8);

/// Managed callback recording a spoken chat bubble line (`_table.NoteBubble(...)`).
pub type NoteBubbleCb = unsafe extern "C" fn(
    obj: isize,
    obj_type: u8,
    text_ptr: *const u8,
    text_len: usize,
    decay_sec: f32,
    channel: i32,
);

/// Managed callback dismissing active overhead chat bubbles (`_table.NoteDismissBubbles(...)`): the creatures' only,
/// or with `creatures_only` 0 every object's.
pub type DismissBubblesCb = unsafe extern "C" fn(creatures_only: u8);

static K_ENABLED: KnobRef = KnobRef::new(b"nameplate.enabled");

// ---- BandWords state & trampolines (6 hooks) ---------------------------------------------

static BAND_GEN: AtomicI32 = AtomicI32::new(0);

static ORIG_TLK_SET_OVERRIDE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_TLK_CLEAR_OVERRIDES: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_TLK_OPEN_ALT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_TLK_CLOSE_ALT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_TLK_RELOAD: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_RULES_RELOAD: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

// ---- NameplateService state & trampolines (6 hooks) --------------------------------------

static APP_MGR_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static ARMED: AtomicBool = AtomicBool::new(false);
static SUPPRESSED: AtomicBool = AtomicBool::new(false);
static CHAT_HOOKED: AtomicBool = AtomicBool::new(false);
static BUBBLE_SEEN: AtomicBool = AtomicBool::new(false);
static PROBED: AtomicBool = AtomicBool::new(false);
static LAYOUT_ROT: AtomicBool = AtomicBool::new(false);

static ENGINE_MODE: AtomicI32 = AtomicI32::new(-1);
static IN_PLATE: AtomicI32 = AtomicI32::new(0);
static CHANNEL: AtomicI32 = AtomicI32::new(-1);

static ORIG_SET_MODE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_BUBBLE_TEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_CREATURE_PLATE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_PLACEABLE_PLATE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_ITEM_PLATE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_HILITE_AREA: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CHAT_NEXT_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static NOTE_PLATE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NOTE_BUBBLE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DISMISS_BUBBLES_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

const REQUIRED_SYMS: &[SymId] = &[
    SymId::SetChatBubbleMode,
    SymId::SetPopUpBubbleText,
    SymId::CreatureShowFeedbackBubbleText,
    SymId::PlaceableShowFeedbackBubbleText,
    SymId::ItemShowFeedbackBubbleText,
    SymId::AppManager,
    SymId::GetGameObject,
    SymId::GetModule,
    SymId::ExoStringDtor,
];

const REQUIRED_CLASSES: &[&str] = &[
    "CNWCObject",
    "CNWCCreature",
    "CNWCPlaceable",
    "CNWCCreatureStats",
    "CGuiInGamePopUpBubble",
    "CNWCModule",
    "CNWCArea",
    "CClientExoApp",
    "CClientExoAppInternal",
    "Camera",
];

// ---------------------------------------------------------------------------
// BandWords (6 TLK / rules invalidation hooks + 2DA strref reader)
// ---------------------------------------------------------------------------

/// Mark cached damage-band captions stale (`BandWords.Stale`).
#[inline]
pub fn band_words_stale() {
    let _ = BAND_GEN.fetch_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
        let mut tracker = BandGenTracker {
            generation: cur,
            seen_generation: -1,
        };
        tracker.mark_stale();
        Some(tracker.generation)
    });
}

/// Current invalidation generation counter for `BandWords`.
#[inline]
pub fn band_words_generation() -> i32 {
    BAND_GEN.load(Ordering::Acquire)
}

/// Install all 6 `BandWords` invalidation hooks. Returns `true` when every hook installed.
pub fn band_words_install(ctx: &mut HostContext<'_>) -> bool {
    let s1 = ctx.hooks.chain_sym(
        SymId::TlkSetOverride,
        on_tlk_set_override as *const () as usize as isize,
        50,
    );
    ORIG_TLK_SET_OVERRIDE.store(s1.cast::<c_void>(), Ordering::Release);
    let ok1 = !s1.is_null();

    let s2 = ctx.hooks.chain_sym(
        SymId::TlkClearOverrides,
        on_tlk_clear_overrides as *const () as usize as isize,
        50,
    );
    ORIG_TLK_CLEAR_OVERRIDES.store(s2.cast::<c_void>(), Ordering::Release);
    let ok2 = !s2.is_null();

    let s3 = ctx.hooks.chain_sym(
        SymId::TlkOpenFileAlternate,
        on_tlk_open_alt as *const () as usize as isize,
        50,
    );
    ORIG_TLK_OPEN_ALT.store(s3.cast::<c_void>(), Ordering::Release);
    let ok3 = !s3.is_null();

    let s4 = ctx.hooks.chain_sym(
        SymId::TlkCloseFileAlternate,
        on_tlk_close_alt as *const () as usize as isize,
        50,
    );
    ORIG_TLK_CLOSE_ALT.store(s4.cast::<c_void>(), Ordering::Release);
    let ok4 = !s4.is_null();

    let s5 = ctx.hooks.chain_sym(
        SymId::TlkReload,
        on_tlk_reload as *const () as usize as isize,
        50,
    );
    ORIG_TLK_RELOAD.store(s5.cast::<c_void>(), Ordering::Release);
    let ok5 = !s5.is_null();

    let ok6 = store_trampoline(
        &ORIG_RULES_RELOAD,
        ctx.hooks.install_sym(
            SymId::RulesReloadAll,
            on_rules_reload as *const () as usize as isize,
        ),
    );
    ok1 && ok2 && ok3 && ok4 && ok5 && ok6
}

unsafe extern "C" fn on_tlk_set_override(self_ptr: isize, strref: u32, text: isize) {
    if let Some(orig) = unsafe { read_slot::<TlkSetOverrideFn>(&ORIG_TLK_SET_OVERRIDE) } {
        unsafe { orig(self_ptr, strref, text) };
    }
    band_words_stale();
}

unsafe extern "C" fn on_tlk_clear_overrides(self_ptr: isize) {
    if let Some(orig) = unsafe { read_slot::<TlkClearOverridesFn>(&ORIG_TLK_CLEAR_OVERRIDES) }
    {
        unsafe { orig(self_ptr) };
    }
    band_words_stale();
}

unsafe extern "C" fn on_tlk_open_alt(self_ptr: isize, file: isize) -> i32 {
    let r = if let Some(orig) =
        unsafe { read_slot::<TlkOpenFileAlternateFn>(&ORIG_TLK_OPEN_ALT) }
    {
        unsafe { orig(self_ptr, file) }
    } else {
        0
    };
    band_words_stale();
    r
}

unsafe extern "C" fn on_tlk_close_alt(self_ptr: isize) {
    if let Some(orig) =
        unsafe { read_slot::<TlkCloseFileAlternateFn>(&ORIG_TLK_CLOSE_ALT) }
    {
        unsafe { orig(self_ptr) };
    }
    band_words_stale();
}

unsafe extern "C" fn on_tlk_reload(self_ptr: isize) -> i32 {
    let r = if let Some(orig) = unsafe { read_slot::<TlkReloadFn>(&ORIG_TLK_RELOAD) } {
        unsafe { orig(self_ptr) }
    } else {
        0
    };
    band_words_stale();
    r
}

unsafe extern "C" fn on_rules_reload(self_ptr: isize) {
    if let Some(orig) = unsafe { read_trampoline::<RulesReloadAllFn>(&ORIG_RULES_RELOAD) } {
        unsafe { orig(self_ptr) };
    }
    band_words_stale();
}

/// Read `STRING_REF` integers for every row of `damagelevels.2da` into `out`.
///
/// Returns `-1` when rules, TLK, or the 2DA table are not reachable yet; otherwise returns the
/// number of rows written (`0..=min(out.len(), 256)`), with `-1` in slots whose cell failed to parse.
pub fn band_words_read_strrefs(out: &mut [i32]) -> i32 {
    let rules_sym = symbols::resolve_sym(SymId::Rules);
    let tlk_sym = symbols::resolve_sym(SymId::TlkTable);
    if rules_sym <= 0 || tlk_sym <= 0 {
        return -1;
    }
    let rules = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(rules_sym as usize))
    };
    let tlk = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(tlk_sym as usize))
    };
    if rules == 0 || tlk == 0 {
        return -1;
    }
    let arrays = unsafe { CNWRules::new(rules).two_dim_arrays() };
    if arrays == 0 {
        return -1;
    }
    let table = unsafe { CTwoDimArrays::new(arrays).damage_levels() };
    if table == 0 {
        return -1;
    }
    let Some(get_int) = crate::engine::engine_gen::fns::c2_da_get_int_entry() else {
        return -1;
    };
    let Some(exo_init) = crate::engine::engine_gen::fns::exo_string_init() else {
        return -1;
    };
    let Some(exo_dtor) = crate::engine::engine_gen::fns::exo_string_dtor() else {
        return -1;
    };

    let raw_rows = unsafe { C2DA::new(table).rows() };
    let count = if raw_rows <= 0 {
        0
    } else {
        (raw_rows as usize).min(BAND_WORDS_MAX_ROWS).min(out.len())
    };

    #[repr(C, align(8))]
    struct AlignedExo([u8; 32]);
    let mut col_buf = AlignedExo([0u8; 32]);
    let mut col_name = *b"STRING_REF\0";
    let col_ptr = col_buf.0.as_mut_ptr() as usize as isize;
    unsafe { exo_init(col_ptr, col_name.as_mut_ptr(), u32::MAX) };

    for (row, slot) in out.iter_mut().take(count).enumerate() {
        let mut strref: i32 = -1;
        let ok = unsafe { get_int(table, row as i32, col_ptr, &mut strref) };
        *slot = if ok != 0 && strref != -1 { strref } else { -1 };
    }

    unsafe { exo_dtor(col_ptr) };
    count as i32
}

// ---------------------------------------------------------------------------
// NameplateService (6 hooks + suppression master)
// ---------------------------------------------------------------------------

/// Ensure `APP_MGR_SYM` is populated lazily even before `init()` (matches `NameplateNative.Ready`).
#[inline]
fn ensure_app_mgr_sym() -> isize {
    let cur = APP_MGR_SYM.load(Ordering::Acquire);
    if !cur.is_null() {
        return cur as usize as isize;
    }
    let sym = symbols::resolve_sym(SymId::AppManager);
    if sym > 0 {
        APP_MGR_SYM.store(
            core::ptr::with_exposed_provenance_mut(sym as usize),
            Ordering::Release,
        );
    }
    sym
}

/// Install the nameplate/bubble hooks (`SetChatBubbleMode`, `SetPopUpBubbleText`,
/// 3 `ShowFeedbackBubbleText` hooks, optional chained `HandleServerToPlayerChat`, and optional `HiliteAreaObjects`).
pub fn init(
    ctx: &mut HostContext<'_>,
    note_plate_cb: Option<NotePlateCb>,
    note_bubble_cb: Option<NoteBubbleCb>,
    dismiss_bubbles_cb: Option<DismissBubblesCb>,
) -> bool {
    store_opt_fn(&NOTE_PLATE_CB, note_plate_cb);
    store_opt_fn(&NOTE_BUBBLE_CB, note_bubble_cb);
    store_opt_fn(&DISMISS_BUBBLES_CB, dismiss_bubbles_cb);

    if !require_syms(ctx, REQUIRED_SYMS, "NameplateService") {
        return false;
    }
    if !require_classes(ctx, REQUIRED_CLASSES, "NameplateService") {
        return false;
    }

    let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
    if app_mgr > 0 {
        APP_MGR_SYM.store(
            core::ptr::with_exposed_provenance_mut(app_mgr as usize),
            Ordering::Release,
        );
    }

    // Critical pair first: neither arms unless both take.
    let mode_ok = store_trampoline(
        &ORIG_SET_MODE,
        ctx.hooks.install_sym(
            SymId::SetChatBubbleMode,
            on_set_chat_bubble_mode as *const () as usize as isize,
        ),
    );
    let text_ok = store_trampoline(
        &ORIG_BUBBLE_TEXT,
        ctx.hooks.install_sym(
            SymId::SetPopUpBubbleText,
            on_set_pop_up_bubble_text as *const () as usize as isize,
        ),
    );
    if !mode_ok || !text_ok {
        let mode_s = if mode_ok { "hooked" } else { "unresolved" };
        let text_s = if text_ok { "hooked" } else { "unresolved" };
        ctx.log.info(&format!(
            "NameplateService: standing down (mode={mode_s} text={text_s}) -- suppression never arms, vanilla plates and bubbles draw as they always did"
        ));
        return false;
    }

    let _ = store_trampoline(
        &ORIG_CREATURE_PLATE,
        ctx.hooks.install_sym(
            SymId::CreatureShowFeedbackBubbleText,
            on_creature_plate as *const () as usize as isize,
        ),
    );
    let _ = store_trampoline(
        &ORIG_PLACEABLE_PLATE,
        ctx.hooks.install_sym(
            SymId::PlaceableShowFeedbackBubbleText,
            on_placeable_plate as *const () as usize as isize,
        ),
    );
    let _ = store_trampoline(
        &ORIG_ITEM_PLATE,
        ctx.hooks.install_sym(
            SymId::ItemShowFeedbackBubbleText,
            on_item_plate as *const () as usize as isize,
        ),
    );

    let chat_slot = ctx.hooks.chain_sym(
        SymId::HandleServerToPlayerChat,
        on_server_chat as *const () as usize as isize,
        CHAT_LATCH_PRIORITY,
    );
    if !chat_slot.is_null() {
        CHAT_NEXT_SLOT.store(chat_slot.cast::<c_void>(), Ordering::Release);
        CHAT_HOOKED.store(true, Ordering::Release);
    } else {
        CHAT_NEXT_SLOT.store(core::ptr::null_mut(), Ordering::Release);
        CHAT_HOOKED.store(false, Ordering::Release);
        ctx.log
            .info("NameplateService: channel styling disabled (chat handler unhooked)");
    }

    if !store_trampoline(
        &ORIG_HILITE_AREA,
        ctx.hooks.install_sym(
            SymId::HiliteAreaObjects,
            on_hilite_area_objects as *const () as usize as isize,
        ),
    ) {
        ctx.log
            .info("NameplateService: Tab-release bubble dismiss disabled (HiliteAreaObjects unhooked)");
    }

    ARMED.store(true, Ordering::Release);
    ctx.log.info(
        "NameplateService: armed (vanilla bubbles suppressed via text-bubble mode 0 while nameplate.enabled)",
    );
    true
}

/// Whether nameplate hooks armed successfully.
#[inline]
pub fn armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

/// Whether vanilla text-bubble mode-0 suppression is currently active (`NameplateService.Suppressing`).
#[inline]
pub fn suppressing() -> bool {
    SUPPRESSED.load(Ordering::Acquire)
}

/// Whether the optional `HandleServerToPlayerChat` chain hook is live.
#[inline]
pub fn chat_hooked() -> bool {
    CHAT_HOOKED.load(Ordering::Acquire)
}

/// Last text-bubble mode requested by the engine (`NameplateService.EngineMode`).
#[inline]
pub fn engine_mode() -> i32 {
    ENGINE_MODE.load(Ordering::Acquire)
}

/// Set `ENGINE_MODE` (for tests or compatibility).
#[inline]
pub fn set_engine_mode(mode: i32) {
    ENGINE_MODE.store(mode, Ordering::Release);
}

/// Toggle vanilla text-bubble mode-0 suppression on the frame edge (`NameplateService.ApplyMaster`).
pub fn apply_master(on: bool) {
    SUPPRESSED.store(on, Ordering::Release);
    let mode = if on {
        0
    } else {
        restore_bubble_mode(ENGINE_MODE.load(Ordering::Acquire))
    };
    if let Some(orig) = unsafe { read_trampoline::<SetChatBubbleModeFn>(&ORIG_SET_MODE) } {
        unsafe { orig(mode) };
    }
    if on {
        crate::runtime::log::global_info("[nameplate] master on: engine at text-bubble mode 0");
    } else {
        crate::runtime::log::global_info(&format!(
            "[nameplate] master off: engine bubble mode {mode} restored"
        ));
    }
}

unsafe extern "C" fn on_set_chat_bubble_mode(mode: i32) {
    let orig = unsafe { read_trampoline::<SetChatBubbleModeFn>(&ORIG_SET_MODE) };
    if !ARMED.load(Ordering::Acquire) {
        if let Some(f) = orig {
            unsafe { f(mode) };
        }
        return;
    }
    crate::runtime::log::global_info(&format!("[nameplate] text-bubble-mode {mode} requested"));
    ENGINE_MODE.store(mode, Ordering::Release);
    let suppressed = SUPPRESSED.load(Ordering::Acquire);
    let forwarded = effective_bubble_mode(suppressed, mode);
    if let Some(f) = orig {
        unsafe { f(forwarded) };
    }
    if suppressed
        && !mode_has_bubbles(mode)
        && let Some(cb) = unsafe { read_trampoline::<DismissBubblesCb>(&DISMISS_BUBBLES_CB) }
    {
        unsafe { cb(0) };
    }
}

unsafe extern "C" fn on_creature_plate(self_ptr: isize) {
    IN_PLATE.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) =
        unsafe { read_trampoline::<CreatureShowFeedbackBubbleTextFn>(&ORIG_CREATURE_PLATE) }
    {
        unsafe { orig(self_ptr) };
    }
    IN_PLATE.fetch_sub(1, Ordering::Relaxed);
}

unsafe extern "C" fn on_placeable_plate(self_ptr: isize) {
    IN_PLATE.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) =
        unsafe { read_trampoline::<PlaceableShowFeedbackBubbleTextFn>(&ORIG_PLACEABLE_PLATE) }
    {
        unsafe { orig(self_ptr) };
    }
    IN_PLATE.fetch_sub(1, Ordering::Relaxed);
}

unsafe extern "C" fn on_item_plate(self_ptr: isize) {
    IN_PLATE.fetch_add(1, Ordering::Relaxed);
    if let Some(orig) = unsafe { read_trampoline::<ItemShowFeedbackBubbleTextFn>(&ORIG_ITEM_PLATE) }
    {
        unsafe { orig(self_ptr) };
    }
    IN_PLATE.fetch_sub(1, Ordering::Relaxed);
}

/// Bubble text byte cap: a spoken line is a chat line, well under this; past it the bubble shows the head
/// of the text. The text is Latin-1, so any byte is a character boundary.
const MAX_BUBBLE_BYTES: usize = 4096;

/// Copy the bubble text behind the `CExoString` at `exo` into `out`, cut at its length, and return
/// `(copied, full)`: the bytes copied and the text's whole length, which the decay is timed by.
///
/// # Safety
/// `exo` is 0 or points to a readable `CExoString`.
unsafe fn copy_bubble_text(exo: isize, out: &mut [u8]) -> (usize, usize) {
    if exo == 0 {
        return (0, 0);
    }
    let (bytes, _) =
        unsafe { read_exo_bytes(core::ptr::with_exposed_provenance::<u8>(exo as usize), MAX_EXO_LEN) };
    let copied = bytes.len().min(out.len());
    out[..copied].copy_from_slice(&bytes[..copied]);
    (copied, bytes.len())
}

unsafe extern "C" fn on_set_pop_up_bubble_text(
    self_ptr: isize,
    exo: isize,
    force_show: i32,
    per_char: f32,
    fixed_sec: f32,
) {
    let live = SUPPRESSED.load(Ordering::Acquire) && self_ptr != 0;
    let bank = live && K_ENABLED.bool_or(true);
    let in_plate = IN_PLATE.load(Ordering::Relaxed);

    // CRITICAL Win64 ABI: by-value `CExoString` at `exo` is destroyed by the callee, so we MUST
    // copy the bytes out BEFORE forwarding to `ORIG_BUBBLE_TEXT` or Windows sees an empty/freed buffer.
    let mut stack_buf = [0u8; MAX_BUBBLE_BYTES];
    let (stack_len, full_len) = if bank && in_plate == 0 {
        unsafe { copy_bubble_text(exo, &mut stack_buf) }
    } else {
        (0, 0)
    };
    let copied_text: &[u8] = &stack_buf[..stack_len];

    if let Some(orig) = unsafe { read_trampoline::<SetPopUpBubbleTextFn>(&ORIG_BUBBLE_TEXT) } {
        unsafe { orig(self_ptr, exo, force_show, per_char, fixed_sec) };
    }
    if !live {
        return;
    }

    unfreeze_anchor(self_ptr);
    if !bank {
        clear_live_text_latch(self_ptr);
        return;
    }

    let obj_type = type_of(self_ptr);
    let ch = CHANNEL.load(Ordering::Relaxed);
    if in_plate > 0 {
        if let Some(cb) = unsafe { read_trampoline::<NotePlateCb>(&NOTE_PLATE_CB) } {
            unsafe { cb(self_ptr, obj_type) };
        }
    } else if mode_has_bubbles(ENGINE_MODE.load(Ordering::Acquire)) {
        // An empty line goes through too: the engine blanks the speaker's bubble with it.
        let dec = decay(full_len as i32, per_char, fixed_sec);
        if let Some(cb) = unsafe { read_trampoline::<NoteBubbleCb>(&NOTE_BUBBLE_CB) } {
            unsafe {
                cb(
                    self_ptr,
                    obj_type,
                    copied_text.as_ptr(),
                    copied_text.len(),
                    dec,
                    ch,
                )
            };
        }
    }

    if in_plate == 0 && !BUBBLE_SEEN.swap(true, Ordering::AcqRel) {
        let dec = decay(full_len as i32, per_char, fixed_sec);
        crate::runtime::log::global_info(&format!(
            "[nameplate] first bubble: type={obj_type} len={full_len} decay={dec} ch={ch} perChar={per_char} fixed={fixed_sec}"
        ));
    }

    clear_live_text_latch(self_ptr);
}

unsafe extern "C" fn on_server_chat(self_ptr: isize, channel: u8) {
    let prev = CHANNEL.swap(channel as i32, Ordering::Relaxed);
    if let Some(next) = unsafe { read_slot::<HandleServerToPlayerChatFn>(&CHAT_NEXT_SLOT) } {
        unsafe { next(self_ptr, channel) };
    }
    CHANNEL.store(prev, Ordering::Relaxed);
}

unsafe extern "C" fn on_hilite_area_objects(self_ptr: isize, on: i32) {
    if let Some(orig) = unsafe { read_trampoline::<HiliteAreaObjectsFn>(&ORIG_HILITE_AREA) } {
        unsafe { orig(self_ptr, on) };
    }
    if should_dismiss_bubbles_on_hilite(
        SUPPRESSED.load(Ordering::Acquire),
        K_ENABLED.bool_or(true),
        on,
    ) && let Some(cb) = unsafe { read_trampoline::<DismissBubblesCb>(&DISMISS_BUBBLES_CB) }
    {
        unsafe { cb(1) };
    }
}

// ---------------------------------------------------------------------------
// NameplateNative engine memory reads
// ---------------------------------------------------------------------------

/// Whether the `AppManager -> GetGameObject` chain is resolved (`NameplateNative.Ready`).
#[inline]
pub fn ready() -> bool {
    ensure_app_mgr_sym() > 0 && crate::engine::engine_gen::fns::get_game_object().is_some()
}

/// Resolve a live `CNWCObject*` from an object id, or `0` (`NameplateNative.GameObject`).
#[inline]
pub fn game_object(id: u32) -> isize {
    if ensure_app_mgr_sym() <= 0 {
        return 0;
    }
    let app = unsafe { live_exo_app(&APP_MGR_SYM) };
    if app == 0 {
        return 0;
    }
    unsafe { CClientExoApp::new(app).get_game_object(id) }
        .map(|o| o.ptr)
        .unwrap_or(0)
}

#[inline]
pub fn id_of(obj: isize) -> u32 {
    if obj == 0 {
        0
    } else {
        unsafe { CNWCObject::new(obj).id() }
    }
}

#[inline]
pub fn type_of(obj: isize) -> u8 {
    if obj == 0 {
        0
    } else {
        unsafe { CNWCObject::new(obj).r#type() }
    }
}

#[inline]
pub fn retired(obj: isize) -> bool {
    obj != 0 && unsafe { CNWCObject::new(obj).retired() } == 1
}

#[inline]
pub fn bubble_ptr(obj: isize) -> isize {
    if obj == 0 {
        0
    } else {
        unsafe { CNWCObject::new(obj).bubble().ptr }
    }
}

/// Read the raw GL-window bubble anchor `(x, y)` (`NameplateNative.AnchorRaw`).
#[inline]
pub fn anchor_raw(obj: isize) -> Option<(f32, f32)> {
    let bp = bubble_ptr(obj);
    if bp == 0 {
        return None;
    }
    let b = CGuiInGamePopUpBubble::new(bp);
    Some(unsafe { (b.anchor_x(), b.anchor_y()) })
}

/// Clear the bubble's live-text latch (`NameplateNative.ClearLiveTextLatch`).
#[inline]
pub fn clear_live_text_latch(obj: isize) {
    let bp = bubble_ptr(obj);
    if bp != 0 {
        unsafe { CGuiInGamePopUpBubble::new(bp).set_live_text(0) };
    }
}

/// Un-toggle-off the object's bubble panel so its projected anchor refreshes (`NameplateNative.UnfreezeAnchor`).
#[inline]
pub fn unfreeze_anchor(obj: isize) {
    let bp = bubble_ptr(obj);
    if bp != 0
        && let Some(un_toggle) = crate::engine::engine_gen::fns::gui_panel_un_toggle_off()
    {
        unsafe { un_toggle(bp) };
    }
}

/// Poll whether the engine's per-class feedback plate is up (`NameplateNative.Plated`).
pub fn plated(obj: isize, obj_type: u8) -> bool {
    if obj == 0 {
        return false;
    }
    if !PROBED.load(Ordering::Acquire) && obj_type == TYPE_CREATURE {
        if !PROBED.swap(true, Ordering::AcqRel) {
            let reg = builds::global();
            let ok_c = unsafe { reg.probe_class("CNWCCreature", obj as usize) };
            let ok_o = unsafe { reg.probe_class("CNWCObject", obj as usize) };
            if !ok_c || !ok_o {
                LAYOUT_ROT.store(true, Ordering::Release);
                crate::runtime::log::global_always(
                    "nameplate: standing down as a unit -- engine layout probe failed on this build",
                );
            }
        }
    }
    if LAYOUT_ROT.load(Ordering::Acquire) {
        return false;
    }
    match obj_type {
        TYPE_CREATURE => unsafe { CNWCCreature::new(obj).plated() != 0 },
        TYPE_PLACEABLE => unsafe { CNWCPlaceable::new(obj).plated() != 0 },
        TYPE_ITEM => unsafe { CNWCObject::new(obj).item_plated() != 0 },
        _ => false,
    }
}

/// Read `ObjectTextBubbleOverride` mode (`1`, `2`, `3`, or `0`) (`NameplateNative.OverrideMode`).
#[inline]
pub fn override_mode(obj: isize) -> i32 {
    if obj == 0 {
        return 0;
    }
    let m = unsafe { CNWCObject::new(obj).override_mode() };
    if matches!(m, 1..=3) { m } else { 0 }
}

/// Compare the engine's Latin1 override bytes against a UTF-16 C# string without allocating
/// (`NameplateNative.OverrideTextIs`).
pub fn override_text_eq_u16(obj: isize, cached_u16: &[u16]) -> bool {
    if obj == 0 {
        return cached_u16.is_empty();
    }
    let o = CNWCObject::new(obj);
    let ptr = unsafe { o.override_text() };
    let len = unsafe { o.override_len() };
    if ptr == 0 || len <= 0 || (len as usize) > MAX_OVERRIDE_LEN {
        return cached_u16.is_empty();
    }
    let ulen = len as usize;
    if cached_u16.len() != ulen {
        return false;
    }
    let bytes = unsafe {
        core::slice::from_raw_parts(
            core::ptr::with_exposed_provenance::<u8>(ptr as usize),
            ulen,
        )
    };
    for i in 0..ulen {
        if cached_u16[i] != bytes[i] as u16 {
            return false;
        }
    }
    true
}

/// Copy raw Latin1 override bytes verbatim into `out` (`NameplateNative.OverrideText`).
pub fn override_text_bytes(obj: isize, out: &mut [u8]) -> usize {
    if obj == 0 || out.is_empty() {
        return 0;
    }
    let o = CNWCObject::new(obj);
    let ptr = unsafe { o.override_text() };
    let len = unsafe { o.override_len() };
    if ptr == 0 || len <= 0 || (len as usize) > MAX_OVERRIDE_LEN {
        return 0;
    }
    let n = (len as usize).min(out.len());
    let src = unsafe {
        core::slice::from_raw_parts(
            core::ptr::with_exposed_provenance::<u8>(ptr as usize),
            n,
        )
    };
    out[..n].copy_from_slice(src);
    n
}

/// Object world position (`NameplateNative.Position`).
#[inline]
pub fn position(obj: isize) -> Vec3 {
    if obj == 0 {
        Vec3::default()
    } else {
        unsafe { CNWCObject::new(obj).position() }
    }
}

#[inline]
fn module_camera() -> Camera {
    if ensure_app_mgr_sym() <= 0 {
        return Camera::new(0);
    }
    let module: CNWCModule = unsafe { live_module(&APP_MGR_SYM) };
    if module.is_null() {
        Camera::new(0)
    } else {
        unsafe { module.camera() }
    }
}

/// Live game camera world position (`NameplateNative.CameraPosition`).
pub fn camera_position() -> Option<Vec3> {
    let cam = module_camera();
    if cam.is_null() {
        None
    } else {
        Some(unsafe { cam.pos() })
    }
}

/// Live game camera forward axis (`NameplateNative.CameraForward`).
pub fn camera_forward() -> Option<Vec3> {
    let cam = module_camera();
    if cam.is_null() {
        return None;
    }
    let q = unsafe { cam.rot() };
    let (qw, qx, qy, qz) = (q.w, q.x, q.y, q.z);
    Some(Vec3 {
        x: -2.0 * (qx * qz + qw * qy),
        y: -2.0 * (qy * qz - qw * qx),
        z: -(1.0 - 2.0 * (qx * qx + qy * qy)),
    })
}

/// Camera viewport rect `[x, y, w, h]` unfiltered (`NameplateNative.CameraViewportRect`).
pub fn camera_viewport_rect() -> Option<[f32; 4]> {
    let cam = module_camera();
    if cam.is_null() {
        return None;
    }
    Some(unsafe { [cam.view_x(), cam.view_y(), cam.view_w(), cam.view_h()] })
}

/// GL viewport rect `[x, y, w, h]` via `GetViewPort` (`NameplateNative.GlViewportRect`).
pub fn gl_viewport_rect() -> Option<[f32; 4]> {
    let get_vp = crate::engine::engine_gen::fns::get_view_port()?;
    let mut buf = [0.0f32; 4];
    unsafe { get_vp(buf.as_mut_ptr()) };
    if buf[2] > 0.0 && buf[3] > 0.0 {
        Some(buf)
    } else {
        None
    }
}

/// Effective viewport rect: camera's own if both extents are non-zero, else GL viewport
/// (`NameplateNative.ViewportRect`).
pub fn viewport_rect() -> Option<[f32; 4]> {
    if let Some(r) = camera_viewport_rect()
        && r[2] != 0.0
        && r[3] != 0.0
    {
        return Some(r);
    }
    gl_viewport_rect()
}

/// Player's current area id (`NameplateNative.PlayerAreaId`).
pub fn player_area_id() -> u32 {
    if ensure_app_mgr_sym() <= 0 {
        return 0;
    }
    let module = unsafe { live_module(&APP_MGR_SYM) };
    if module.is_null() {
        return 0;
    }
    let area = unsafe { module.current_area() };
    if area.is_null() {
        0
    } else {
        unsafe { area.id() }
    }
}

/// Creature's area id (`NameplateNative.CreatureAreaId`).
#[inline]
pub fn creature_area_id(obj: isize, obj_type: u8) -> u32 {
    if obj != 0 && obj_type == TYPE_CREATURE {
        unsafe { CNWCCreature::new(obj).area() }
    } else {
        0
    }
}

/// Mouse-over feedback option word (`NameplateNative.FeedbackWord`).
pub fn feedback_word() -> i32 {
    if ensure_app_mgr_sym() <= 0 {
        return 0;
    }
    let intern = unsafe { live_internal(&APP_MGR_SYM) };
    if intern.is_null() {
        0
    } else {
        unsafe { intern.feedback_word() }
    }
}

/// Creature's damage level row, or `-1` (`NameplateNative.DamageLevel`).
#[inline]
pub fn damage_level(obj: isize, obj_type: u8) -> i32 {
    if obj == 0 || obj_type != TYPE_CREATURE {
        return -1;
    }
    let stats = unsafe { CNWCCreature::new(obj).stats() };
    if stats.is_null() {
        -1
    } else {
        unsafe { stats.damage() as i32 }
    }
}

/// Creature reaction byte (`NameplateNative.Reaction`).
#[inline]
pub fn reaction(obj: isize, obj_type: u8) -> u8 {
    if obj != 0 && obj_type == TYPE_CREATURE {
        unsafe { CNWCCreature::new(obj).attitude() }
    } else {
        0
    }
}

#[inline]
fn is_latin1_ws(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, 0x0b | 0x85 | 0xa0)
}

#[inline]
fn trim_latin1_ws(s: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut end = s.len();
    while start < end && is_latin1_ws(s[start]) {
        start += 1;
    }
    while end > start && is_latin1_ws(s[end - 1]) {
        end -= 1;
    }
    &s[start..end]
}

#[inline]
unsafe fn bounded_latin1<'a>(ptr: isize, len: u32, max_len: usize) -> &'a [u8] {
    let ulen = len as usize;
    if ptr == 0 || ulen == 0 || ulen > max_len {
        return &[];
    }
    unsafe {
        core::slice::from_raw_parts(
            core::ptr::with_exposed_provenance::<u8>(ptr as usize),
            ulen,
        )
    }
}

/// Copy creature's trimmed Latin1 display name (`override` else `first last`) into `out`
/// (`NameplateNative.CreatureName`).
pub fn creature_name_bytes(obj: isize, obj_type: u8, out: &mut [u8]) -> usize {
    if obj == 0 || obj_type != TYPE_CREATURE || out.is_empty() {
        return 0;
    }
    let stats = unsafe { CNWCCreature::new(obj).stats() };
    if stats.is_null() {
        return 0;
    }
    let over = trim_latin1_ws(unsafe {
        bounded_latin1(stats.override_name(), stats.override_name_len(), MAX_NAME_LEN)
    });
    if !over.is_empty() {
        let n = over.len().min(out.len());
        out[..n].copy_from_slice(&over[..n]);
        return n;
    }
    let first = trim_latin1_ws(unsafe {
        bounded_latin1(stats.first_name(), stats.first_name_len(), MAX_NAME_LEN)
    });
    let last = trim_latin1_ws(unsafe {
        bounded_latin1(stats.last_name(), stats.last_name_len(), MAX_NAME_LEN)
    });
    if first.is_empty() {
        let n = last.len().min(out.len());
        out[..n].copy_from_slice(&last[..n]);
        return n;
    }
    if last.is_empty() {
        let n = first.len().min(out.len());
        out[..n].copy_from_slice(&first[..n]);
        return n;
    }
    let mut pos = first.len().min(out.len());
    out[..pos].copy_from_slice(&first[..pos]);
    if pos < out.len() {
        out[pos] = b' ';
        pos += 1;
    }
    let rem = (out.len() - pos).min(last.len());
    out[pos..pos + rem].copy_from_slice(&last[..rem]);
    pos + rem
}

/// Copy placeable's trimmed Latin1 name into `out` (`NameplateNative.PlaceableName`).
pub fn placeable_name_bytes(obj: isize, out: &mut [u8]) -> usize {
    if obj == 0 || out.is_empty() {
        return 0;
    }
    let p = CNWCPlaceable::new(obj);
    let name = trim_latin1_ws(unsafe { bounded_latin1(p.name(), p.name_len(), MAX_NAME_LEN) });
    let n = name.len().min(out.len());
    out[..n].copy_from_slice(&name[..n]);
    n
}

/// Read object's portrait resref into `out` via `CNWCObject::GetPortrait` (`NameplateNative.Portrait`).
pub fn portrait_bytes(obj: isize, size: u8, out: &mut [u8]) -> usize {
    if obj == 0 || out.is_empty() || LAYOUT_ROT.load(Ordering::Acquire) {
        return 0;
    }
    let vtbl = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(obj as usize))
    };
    if vtbl == 0 {
        return 0;
    }
    let o = CNWCObject::new(obj);
    if unsafe { o.get_portrait_fn() } == 0 {
        return 0;
    }
    // CResRef is 17 bytes (char[16] + length byte); 32-byte zeroed scratch prevents stack smash.
    let mut buf = [0u8; 32];
    unsafe { o.get_portrait(buf.as_mut_ptr().cast::<c_void>(), size) };
    let mut n = 0usize;
    while n < 16 && buf[n] != 0 {
        n += 1;
    }
    let copy = n.min(out.len());
    out[..copy].copy_from_slice(&buf[..copy]);
    copy
}

/// Reset module statics for deterministic testing.
#[cfg(test)]
pub fn reset_for_test() {
    ARMED.store(false, Ordering::Release);
    SUPPRESSED.store(false, Ordering::Release);
    CHAT_HOOKED.store(false, Ordering::Release);
    BUBBLE_SEEN.store(false, Ordering::Release);
    PROBED.store(false, Ordering::Release);
    LAYOUT_ROT.store(false, Ordering::Release);
    ENGINE_MODE.store(-1, Ordering::Release);
    IN_PLATE.store(0, Ordering::Release);
    CHANNEL.store(-1, Ordering::Release);
    BAND_GEN.store(0, Ordering::Release);
    ORIG_SET_MODE.store(core::ptr::null_mut(), Ordering::Release);
    ORIG_BUBBLE_TEXT.store(core::ptr::null_mut(), Ordering::Release);
    ORIG_CREATURE_PLATE.store(core::ptr::null_mut(), Ordering::Release);
    ORIG_PLACEABLE_PLATE.store(core::ptr::null_mut(), Ordering::Release);
    ORIG_ITEM_PLATE.store(core::ptr::null_mut(), Ordering::Release);
    ORIG_HILITE_AREA.store(core::ptr::null_mut(), Ordering::Release);
    CHAT_NEXT_SLOT.store(core::ptr::null_mut(), Ordering::Release);
    NOTE_PLATE_CB.store(core::ptr::null_mut(), Ordering::Release);
    NOTE_BUBBLE_CB.store(core::ptr::null_mut(), Ordering::Release);
    DISMISS_BUBBLES_CB.store(core::ptr::null_mut(), Ordering::Release);
    APP_MGR_SYM.store(core::ptr::null_mut(), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::sync::SpinMutex;

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());
    static MODE_LOG: AtomicI32 = AtomicI32::new(-99);

    unsafe extern "C" fn fake_set_mode(mode: i32) {
        MODE_LOG.store(mode, Ordering::SeqCst);
    }

    #[test]
    fn band_words_generation_and_null_guards() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        assert_eq!(band_words_generation(), 0);
        band_words_stale();
        assert_eq!(band_words_generation(), 1);
        BAND_GEN.store(i32::MAX, Ordering::Release);
        band_words_stale();
        assert_eq!(band_words_generation(), 0);
        assert_eq!(trim_latin1_ws(b"\x0b\x85\xa0 \tHi\xa0\x85\x0b\r\n"), b"Hi");
        assert_eq!(id_of(0), 0);
        assert_eq!(type_of(0), 0);
        assert!(!retired(0));
        assert_eq!(bubble_ptr(0), 0);
        assert!(anchor_raw(0).is_none());
        assert!(!plated(0, TYPE_CREATURE));
        assert_eq!(override_mode(0), 0);
        assert!(override_text_eq_u16(0, &[]));
        assert!(!override_text_eq_u16(0, &[b'a' as u16]));
        assert_eq!(damage_level(0, TYPE_CREATURE), -1);
        assert_eq!(reaction(0, TYPE_CREATURE), 0);
        let mut buf = [0u8; 32];
        assert_eq!(creature_name_bytes(0, TYPE_CREATURE, &mut buf), 0);
        assert_eq!(placeable_name_bytes(0, &mut buf), 0);
        assert_eq!(portrait_bytes(0, PORTRAIT_SIZE_PLATE, &mut buf), 0);
    }

    #[test]
    fn bubble_text_is_cut_at_the_cap_and_keeps_its_full_length() {
        #[repr(C)]
        struct Exo {
            buf: *const u8,
            len: u32,
        }
        let long = alloc::vec![b'y'; MAX_BUBBLE_BYTES * 4];
        let exo = Exo { buf: long.as_ptr(), len: long.len() as u32 };
        let mut out = [0u8; MAX_BUBBLE_BYTES];
        let at = core::ptr::from_ref(&exo).expose_provenance() as isize;
        assert_eq!(unsafe { copy_bubble_text(at, &mut out) }, (MAX_BUBBLE_BYTES, long.len()));
        let short = Exo { buf: b"Hail".as_ptr(), len: 4 };
        let at = core::ptr::from_ref(&short).expose_provenance() as isize;
        assert_eq!(unsafe { copy_bubble_text(at, &mut out) }, (4, 4));
        assert_eq!(&out[..4], b"Hail");
        assert_eq!(unsafe { copy_bubble_text(0, &mut out) }, (0, 0));
    }

    #[test]
    fn set_chat_bubble_mode_hook_suppression_and_restore() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        MODE_LOG.store(-99, Ordering::SeqCst);
        ORIG_SET_MODE.store(fake_set_mode as *const () as *mut c_void, Ordering::Release);

        // Unarmed: passes through without updating ENGINE_MODE.
        unsafe { on_set_chat_bubble_mode(1) };
        assert_eq!(MODE_LOG.load(Ordering::SeqCst), 1);
        assert_eq!(engine_mode(), -1);

        // Armed + suppressed: records ENGINE_MODE and forwards 0.
        ARMED.store(true, Ordering::Release);
        apply_master(true);
        assert!(suppressing());
        assert_eq!(MODE_LOG.load(Ordering::SeqCst), 0);

        unsafe { on_set_chat_bubble_mode(2) };
        assert_eq!(engine_mode(), 2);
        assert_eq!(MODE_LOG.load(Ordering::SeqCst), 0);

        // Disabling master restores recorded ENGINE_MODE.
        apply_master(false);
        assert!(!suppressing());
        assert_eq!(MODE_LOG.load(Ordering::SeqCst), 2);

        // Unset engine mode falls back to DEFAULT_ENGINE_MODE.
        set_engine_mode(-1);
        apply_master(false);
        assert_eq!(
            MODE_LOG.load(Ordering::SeqCst),
            cx_core::services::nameplate::DEFAULT_ENGINE_MODE
        );
    }

    static HILITE_CALLS: AtomicI32 = AtomicI32::new(0);
    static HILITE_LAST_ON: AtomicI32 = AtomicI32::new(-1);
    static DISMISS_CALLS: AtomicI32 = AtomicI32::new(0);
    static DISMISS_CREATURES_ONLY: AtomicI32 = AtomicI32::new(-1);
    static BUBBLE_NOTES: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn fake_hilite_area(_self: isize, on: i32) {
        HILITE_CALLS.fetch_add(1, Ordering::SeqCst);
        HILITE_LAST_ON.store(on, Ordering::SeqCst);
    }

    unsafe extern "C" fn fake_dismiss_bubbles(creatures_only: u8) {
        DISMISS_CALLS.fetch_add(1, Ordering::SeqCst);
        DISMISS_CREATURES_ONLY.store(creatures_only as i32, Ordering::SeqCst);
    }

    unsafe extern "C" fn fake_note_bubble(_: isize, _: u8, _: *const u8, _: usize, _: f32, _: i32) {
        BUBBLE_NOTES.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn text_bubble_mode_off_ends_every_bubble_and_notes_no_line() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        DISMISS_CALLS.store(0, Ordering::SeqCst);
        BUBBLE_NOTES.store(0, Ordering::SeqCst);
        ORIG_SET_MODE.store(fake_set_mode as *const () as *mut c_void, Ordering::Release);
        store_opt_fn(&DISMISS_BUBBLES_CB, Some(fake_dismiss_bubbles as DismissBubblesCb));
        store_opt_fn(&NOTE_BUBBLE_CB, Some(fake_note_bubble as NoteBubbleCb));
        // Zeroed: no bubble panel, so the hook's own bubble writes stand aside.
        let obj = [0u64; 512];
        let speaker = obj.as_ptr().expose_provenance() as isize;
        let speak = || unsafe { on_set_pop_up_bubble_text(speaker, 0, 1, 1.0, 0.0) };

        // Suppression off: the engine draws its own bubbles and obeys its own mode.
        ARMED.store(true, Ordering::Release);
        unsafe { on_set_chat_bubble_mode(0) };
        assert_eq!(DISMISS_CALLS.load(Ordering::SeqCst), 0);

        SUPPRESSED.store(true, Ordering::Release);
        unsafe { on_set_chat_bubble_mode(2) };
        speak();
        assert_eq!(BUBBLE_NOTES.load(Ordering::SeqCst), 1);
        assert_eq!(DISMISS_CALLS.load(Ordering::SeqCst), 0);

        unsafe { on_set_chat_bubble_mode(0) };
        assert_eq!(DISMISS_CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(DISMISS_CREATURES_ONLY.load(Ordering::SeqCst), 0);
        speak();
        assert_eq!(BUBBLE_NOTES.load(Ordering::SeqCst), 1);

        // "Text only" and "Full" both bring them back.
        unsafe { on_set_chat_bubble_mode(1) };
        speak();
        assert_eq!(BUBBLE_NOTES.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn hilite_off_dismisses_bubbles_only_when_suppressed() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        HILITE_CALLS.store(0, Ordering::SeqCst);
        HILITE_LAST_ON.store(-1, Ordering::SeqCst);
        DISMISS_CALLS.store(0, Ordering::SeqCst);

        ORIG_HILITE_AREA.store(
            fake_hilite_area as *const () as *mut c_void,
            Ordering::Release,
        );
        store_opt_fn(&DISMISS_BUBBLES_CB, Some(fake_dismiss_bubbles as DismissBubblesCb));

        // While not suppressed, Tab release forwards to the engine and does not invoke the CX callback.
        unsafe { on_hilite_area_objects(0x1000, 0) };
        assert_eq!(HILITE_CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(HILITE_LAST_ON.load(Ordering::SeqCst), 0);
        assert_eq!(DISMISS_CALLS.load(Ordering::SeqCst), 0);

        // Suppressed: Tab press (on=1) does NOT dismiss; Tab release (on=0) DOES dismiss.
        SUPPRESSED.store(true, Ordering::Release);
        unsafe { on_hilite_area_objects(0x1000, 1) };
        assert_eq!(HILITE_CALLS.load(Ordering::SeqCst), 2);
        assert_eq!(HILITE_LAST_ON.load(Ordering::SeqCst), 1);
        assert_eq!(DISMISS_CALLS.load(Ordering::SeqCst), 0);

        unsafe { on_hilite_area_objects(0x1000, 0) };
        assert_eq!(HILITE_CALLS.load(Ordering::SeqCst), 3);
        assert_eq!(HILITE_LAST_ON.load(Ordering::SeqCst), 0);
        assert_eq!(DISMISS_CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(DISMISS_CREATURES_ONLY.load(Ordering::SeqCst), 1);
    }
}
