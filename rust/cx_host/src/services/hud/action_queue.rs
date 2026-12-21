//! Live side of the CX action queue panel: polls `CPanelActionQueue` every frame into
//! [`ActionQueueModel`], notes the spell the server sends with a cast (`CPanelActionQueue::AddAction` hook),
//! resolves row text from the game's own data, and hides the stock panel while the CX panel draws.
//!
//! Engine facts (8193.37-17, both OSes): the PlayerInfo update's 'A' block reads the action type and group,
//! the target id (all types but 0 and 2), three floats (types 0, 2, 4, 12, 19), and for types 4 and 19 a DWORD
//! spell id last, then calls `AddAction` (only from `CNWCMessage::HandleServerToPlayerMessage`, whose
//! message is the one `CClientExoApp::GetNWCMessage` returns). So when the hook runs for those two types, the
//! four bytes before the read cursor are the spell id. `AddSpecialAttack` reads actions.2da at row = type
//! too, so special attacks name from the same table.

use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use cx_core::math::scalar::sqrt_f32;
use cx_core::services::action_queue::{
    AqDetail, AqFrame, AqLayout, AqRow, AqSample, ActionQueueModel, NO_SPELL, OBJECT_INVALID,
    QUEUE_CAP, ROW_HAS_DISTANCE, ROW_HAS_ESTIMATE, ROW_HAS_POS, ROW_HAS_SPELL, ROW_HAS_TARGET, ROW_HISTORY,
    ROW_TARGET_GONE, TEXT_ICON, TEXT_NAME, TEXT_SPELL, TEXT_TARGET, action_carries_spell,
};
use cx_core::services::hud_demo::{AqDemo, AqDemoPicks};
use cx_core::services::hud_panel::{AnimStyle, DEFAULT_ICON_PX, ICON_PX_MAX, ICON_PX_MIN, Overflow, plausible_action_name};

use crate::engine::abi::VectorArg;
use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{self, ActionQueueAddActionFn};
use crate::engine::engine_gen::views::{
    CClientExoApp, CGameObject, CGuiInGame, CNWFeat, CNWMessage, CNWRules, CNWSpell, CPanelActionQueue,
    CPanelActionQueueButton,
};
use crate::engine::symbols;
use crate::platform::clock::monotonic_ms;
use crate::platform::sync::SpinMutex;
use crate::runtime::game_gate;
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::hud::hud_panel::{
    StockHide, StrSink, TEXT_BYTES, TextCache, object_name, two_dim_arrays, prettify_label, resref_text, rules, spell_count,
    tlk_text, two_da_int, two_da_string,
};
use crate::services::{live_exo_app, read_trampoline, require_syms, store_trampoline};

static K_ENABLED: KnobRef = KnobRef::new(b"actionqueue.enabled");
static K_MODE: KnobRef = KnobRef::new(b"actionqueue.mode");
static K_DIRECTION: KnobRef = KnobRef::new(b"actionqueue.direction");
static K_SIZE: KnobRef = KnobRef::new(b"actionqueue.size");
static K_HISTORY: KnobRef = KnobRef::new(b"actionqueue.history");
static K_MAX: KnobRef = KnobRef::new(b"actionqueue.max");
static K_WRAP: KnobRef = KnobRef::new(b"actionqueue.wrap");
static K_OVERFLOW: KnobRef = KnobRef::new(b"actionqueue.overflow");
static K_ANIM: KnobRef = KnobRef::new(b"actionqueue.anim");
static K_ENTER_MS: KnobRef = KnobRef::new(b"actionqueue.enterms");
static K_EXIT_MS: KnobRef = KnobRef::new(b"actionqueue.exitms");
static K_SLIDE_MS: KnobRef = KnobRef::new(b"actionqueue.slidems");
static K_ESTIMATES: KnobRef = KnobRef::new(b"actionqueue.estimates");
static K_HIDESTOCK: KnobRef = KnobRef::new(b"actionqueue.hidestock");

static ORIG_ADD_ACTION: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static APP_MGR_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

const PHASE_POST_PRESENT: usize = 2;
/// After the engine's GUI update, before overlays that read the HUD.
const FRAME_PRIORITY: i32 = 58;
/// The stock panel stays hidden only while the CX panel asked for a snapshot this recently.
const SNAPSHOT_STALE_MS: u64 = 1000;
/// A tick never advances animation by more than this (a hitch or a pause).
const MAX_TICK_MS: u64 = 100;
/// An unresolved target name is retried after this long (the object may not have arrived yet).
const NAME_RETRY_MS: u64 = 1000;
const TEXT_CACHE_SLOTS: usize = 128;
/// actions.2da rows the preview scans for ones with a name and an icon.
const PREVIEW_SCAN_ROWS: i32 = 256;

const NS_ACTION_NAME: u64 = 1;
const NS_ACTION_ICON: u64 = 2;
const NS_SPELL_NAME: u64 = 3;
const NS_SPELL_ICON: u64 = 4;
const NS_TARGET: u64 = 5;

const fn key(ns: u64, id: u32) -> u64 {
    (ns << 32) | id as u64
}

const DEFAULT_LAYOUT: AqLayout = AqLayout::DEFAULT;

/// Everything the action queue panel keeps between frames.
pub struct ActionQueueState {
    ready: bool,
    /// The model holds a live poll (cleared once when the panel turns off or the game ends).
    active: bool,
    /// The text cache holds names from the current game (cleared once when it ends).
    text_live: bool,
    model: ActionQueueModel,
    last_tick_ms: u64,
    last_snapshot_ms: u64,
    stock: StockHide,
    text: TextCache<TEXT_CACHE_SLOTS>,
    /// Tests drive the model by hand; the frame poll leaves it alone.
    test_hold: bool,
    /// The panel shows the scripted preview: snapshots, clicks and tooltips use `demo_model` and send nothing.
    preview: bool,
    demo_model: ActionQueueModel,
    demo: AqDemo,
    picks: AqDemoPicks,
}

impl ActionQueueState {
    const fn new() -> Self {
        Self {
            ready: false,
            active: false,
            text_live: false,
            model: ActionQueueModel::new(),
            last_tick_ms: 0,
            last_snapshot_ms: 0,
            stock: StockHide::new(),
            text: TextCache::new(),
            test_hold: false,
            preview: false,
            demo_model: ActionQueueModel::new(),
            demo: AqDemo::NEW,
            picks: AqDemoPicks { actions: [0; 4], n_actions: 0, spells: [0; 4], n_spells: 0 },
        }
    }

    /// The model the panel shows: the preview's while previewing, else the live one.
    fn shown(&mut self) -> &mut ActionQueueModel {
        if self.preview { &mut self.demo_model } else { &mut self.model }
    }
}

static STATE: SpinMutex<ActionQueueState> = SpinMutex::new(ActionQueueState::new());

/// Arm the frame poll and the spell-note hook. Without the hook the panel still runs; rows just carry no spell.
pub fn init(ctx: &mut HostContext<'_>) -> bool {
    if !require_syms(ctx, &[SymId::AppManager], "ActionQueuePanel") {
        return false;
    }
    let app_sym = symbols::resolve_sym(SymId::AppManager);
    APP_MGR_SYM.store(core::ptr::with_exposed_provenance_mut(app_sym as usize), Ordering::Release);

    let hooked = store_trampoline(
        &ORIG_ADD_ACTION,
        ctx.hooks
            .install_sym(SymId::ActionQueueAddAction, on_add_action as *const () as usize as isize),
    );
    if !ctx.frames.register_native(PHASE_POST_PRESENT, FRAME_PRIORITY, on_frame, 0, "ActionQueuePanel") {
        ctx.log.info("ActionQueuePanel: standing down (frame callback not registered) -- the stock action queue draws");
        return false;
    }
    STATE.lock().ready = true;
    if hooked {
        ctx.log.info("ActionQueuePanel: armed (queue poll + AddAction spell notes)");
    } else {
        ctx.log.info("ActionQueuePanel: armed without spell notes (AddAction unresolved) -- casts show no spell");
    }
    true
}

/// The spell id the 'A' block read just before this `AddAction`, or `None`.
///
/// # Safety
/// Runs inside `HandleServerToPlayerMessage`; the message buffer is live for the call.
unsafe fn spell_from_message() -> Option<u32> {
    let app = unsafe { live_exo_app(&APP_MGR_SYM) };
    if app == 0 {
        return None;
    }
    let msg = unsafe { CClientExoApp::new(app).get_nwc_message() }?;
    if msg == 0 {
        return None;
    }
    let m = CNWMessage::new(msg);
    let (buf, len, cur) = unsafe { (m.buffer(), m.length(), m.cursor()) };
    if buf == 0 || cur < 4 || cur > len {
        return None;
    }
    let at = core::ptr::with_exposed_provenance::<[u8; 4]>((buf as usize) + (cur as usize) - 4);
    let spell = u32::from_le_bytes(unsafe { core::ptr::read_unaligned(at) });
    let count = spell_count();
    (count > 0 && spell < count).then_some(spell)
}

unsafe extern "C" fn on_add_action(panel: isize, kind: u16, group: u16, target: u32, pos: VectorArg, icon: isize) {
    if action_carries_spell(kind)
        && let Some(spell) = unsafe { spell_from_message() }
        && let Some(mut s) = STATE.try_lock()
    {
        s.model.note_spell(kind, group, spell);
    }
    if let Some(orig) = unsafe { read_trampoline::<ActionQueueAddActionFn>(&ORIG_ADD_ACTION) } {
        unsafe { orig(panel, kind, group, target, pos, icon) };
    }
}

unsafe extern "C" fn on_frame(_ctx: usize) {
    let Some(mut s) = STATE.try_lock() else {
        return;
    };
    frame(&mut s, monotonic_ms());
}

fn frame(s: &mut ActionQueueState, now: u64) {
    if !s.ready || s.test_hold {
        return;
    }
    let gui = game_gate::in_game_gui() as isize;
    if gui == 0 {
        s.stock.forget();
    }
    let panel = if gui != 0 { unsafe { CGuiInGame::new(gui).action_queue_panel() } } else { CPanelActionQueue::new(0) };
    if !game_gate::in_game() || gui == 0 || !K_ENABLED.bool_or(true) {
        if s.active {
            s.model.reset();
            s.active = false;
        }
        if !game_gate::in_game() && s.text_live {
            s.text.clear();
            s.text_live = false;
        }
        if s.preview {
            s.preview = false;
            s.demo_model.reset();
        }
        s.stock.apply(panel.ptr, false);
        return;
    }
    s.active = true;
    s.text_live = true;

    let mut samples = [AqSample::default(); QUEUE_CAP];
    let mut n = 0usize;
    if !panel.is_null() {
        let cur = unsafe { panel.current() };
        if cur != 0 {
            samples[n] = unsafe { sample_of(cur, true) };
            n += 1;
        }
        let count = unsafe { panel.queued_count() };
        let items = unsafe { panel.queued_items() };
        if count > 0 && items != 0 {
            let items = core::ptr::with_exposed_provenance::<isize>(items as usize);
            for i in 0..(count as usize).min(QUEUE_CAP - n) {
                let btn = unsafe { core::ptr::read_unaligned(items.add(i)) };
                if btn != 0 {
                    samples[n] = unsafe { sample_of(btn, false) };
                    n += 1;
                }
            }
        }
    }
    s.model.ingest(&samples[..n], now);

    let fresh = s.last_snapshot_ms != 0 && now.saturating_sub(s.last_snapshot_ms) <= SNAPSHOT_STALE_MS;
    s.stock.apply(panel.ptr, fresh && K_HIDESTOCK.bool_or(true));
}

/// # Safety
/// `btn` is a live `CPanelActionQueueButton`.
unsafe fn sample_of(btn: isize, current: bool) -> AqSample {
    let b = CPanelActionQueueButton::new(btn);
    let p = unsafe { b.position() };
    AqSample {
        kind: unsafe { b.action_type() },
        group: unsafe { b.group_id() },
        target: unsafe { b.target_id() },
        pos: [p.x, p.y, p.z],
        special: u8::from(unsafe { b.special() } != 0),
        current: u8::from(current),
        _pad: [0; 2],
    }
}

/// Text px a layout falls back to when the caller passes none.
const FALLBACK_TEXT_PX: f32 = 14.0;
/// List and Ticker rows are at least this many text lines tall, and this many text px wide.
const ROW_TEXT_LINES: f32 = 1.6;
const ROW_TEXT_EMS: f32 = 14.0;

/// A duration knob in ms, never negative.
fn ms_or(k: &KnobRef, fallback: f32) -> f32 {
    k.i32_or(fallback as i32).max(0) as f32
}

/// The layout the knobs ask for at `ui_scale` with text of `text_px` (already at UI scale; 0 = 14 px at
/// scale). Pixels scale with the UI; rows grow with the text; counts and durations do not scale.
pub fn default_layout(ui_scale: f32, text_px: f32) -> AqLayout {
    let scale = if ui_scale > 0.0 { ui_scale } else { 1.0 };
    let text = if text_px > 0.0 { text_px } else { FALLBACK_TEXT_PX * scale };
    let cell = K_SIZE.i32_or(DEFAULT_ICON_PX as i32).clamp(ICON_PX_MIN, ICON_PX_MAX) as f32 * scale;
    AqLayout {
        mode: K_MODE.i32_or(DEFAULT_LAYOUT.mode as i32).max(0) as u32,
        direction: K_DIRECTION.i32_or(DEFAULT_LAYOUT.direction as i32).max(0) as u32,
        cell_px: cell,
        row_h: (cell * 0.8).max(text * ROW_TEXT_LINES),
        gap: DEFAULT_LAYOUT.gap * scale,
        width: (DEFAULT_LAYOUT.width * scale).max(text * ROW_TEXT_EMS),
        max_visible: K_MAX.i32_or(DEFAULT_LAYOUT.max_visible as i32).max(0) as u32,
        history: K_HISTORY.i32_or(DEFAULT_LAYOUT.history as i32).max(0) as u32,
        wrap: K_WRAP.i32_or(DEFAULT_LAYOUT.wrap as i32).max(0) as u32,
        overflow: Overflow::from_u32(K_OVERFLOW.i32_or(DEFAULT_LAYOUT.overflow as i32).max(0) as u32) as u32,
        anim_style: AnimStyle::from_u32(K_ANIM.i32_or(DEFAULT_LAYOUT.anim_style as i32).max(0) as u32) as u32,
        enter_ms: ms_or(&K_ENTER_MS, DEFAULT_LAYOUT.enter_ms),
        exit_ms: ms_or(&K_EXIT_MS, DEFAULT_LAYOUT.exit_ms),
        slide_ms: ms_or(&K_SLIDE_MS, DEFAULT_LAYOUT.slide_ms),
        text_px: text,
        room: [0.0; 4],
        _pad: 0,
    }
}

/// actions.2da rows worth showing in the preview: a TLK name that reads as one and an icon, and not a cast
/// (casts show as spells). The first four.
fn pick_actions(out: &mut AqDemoPicks) {
    out.n_actions = 0;
    let t = two_dim_arrays();
    if t.is_null() {
        return;
    }
    let table = unsafe { t.actions() };
    let mut buf = [0u8; TEXT_BYTES];
    for row in 0..PREVIEW_SCAN_ROWS {
        if out.n_actions as usize >= out.actions.len() {
            break;
        }
        let kind = row as u16;
        if action_carries_spell(kind) || two_da_string(table, row, b"ICONRESREF", &mut buf) == 0 {
            continue;
        }
        let Some(strref) = two_da_int(table, row, b"STRING_REF").filter(|&r| r > 0) else {
            continue;
        };
        let n = tlk_text(strref as u32, &mut buf);
        if !plausible_action_name(&buf[..n]) {
            continue;
        }
        out.actions[out.n_actions as usize] = kind;
        out.n_actions += 1;
    }
}

/// Spells with a name and an icon, up to four.
fn pick_spells(out: &mut AqDemoPicks) {
    out.n_spells = 0;
    let mut buf = [0u8; TEXT_BYTES];
    for spell in 0..spell_count().min(PREVIEW_SCAN_ROWS as u32) {
        if out.n_spells as usize >= out.spells.len() {
            break;
        }
        if resolve_spell_name(spell, &mut buf) == 0 || resolve_spell_icon(spell, &mut buf) == 0 {
            continue;
        }
        out.spells[out.n_spells as usize] = spell;
        out.n_spells += 1;
    }
}

/// Turn the scripted preview on or off. Turning it on picks real rows from actions.2da and the spell table
/// (first time, or when the last try found none); returns false when there are none, and the preview stays
/// off. Runs on the game thread (it reads the tables).
pub fn set_preview(on: bool) -> bool {
    let mut s = STATE.lock();
    if !on {
        s.preview = false;
        s.demo_model.reset();
        return true;
    }
    if !s.picks.usable() {
        let mut p = AqDemoPicks::default();
        pick_actions(&mut p);
        pick_spells(&mut p);
        s.picks = p;
    }
    if !s.picks.usable() {
        return false;
    }
    if !s.preview {
        s.preview = true;
        let now = monotonic_ms();
        let ActionQueueState { demo, demo_model, .. } = &mut *s;
        demo.start(demo_model, now);
    }
    true
}

fn resolve_action_name(kind: u16, out: &mut [u8; TEXT_BYTES]) -> usize {
    let t = two_dim_arrays();
    if t.is_null() {
        return 0;
    }
    let table = unsafe { t.actions() };
    if let Some(strref) = two_da_int(table, i32::from(kind), b"STRING_REF")
        && strref > 0
    {
        let n = tlk_text(strref as u32, out);
        if plausible_action_name(&out[..n]) {
            return n;
        }
    }
    let mut label = [0u8; TEXT_BYTES];
    let n = two_da_string(table, i32::from(kind), b"LABEL", &mut label);
    prettify_label(&label[..n], out)
}

fn resolve_action_icon(kind: u16, out: &mut [u8; TEXT_BYTES]) -> usize {
    let t = two_dim_arrays();
    if t.is_null() {
        return 0;
    }
    two_da_string(unsafe { t.actions() }, i32::from(kind), b"ICONRESREF", out)
}

fn spell_at(spell: u32) -> Option<CNWSpell> {
    let r = rules();
    if r == 0 || spell >= spell_count() {
        return None;
    }
    let arr = unsafe { CNWRules::new(r).spell_array() };
    if arr.is_null() {
        return None;
    }
    let s = unsafe { arr.spells() };
    if s.is_null() {
        return None;
    }
    Some(s.at(spell as isize))
}

fn resolve_spell_name(spell: u32, out: &mut [u8; TEXT_BYTES]) -> usize {
    match spell_at(spell) {
        Some(s) => tlk_text(unsafe { s.name() }, out),
        None => 0,
    }
}

fn resolve_spell_icon(spell: u32, out: &mut [u8; TEXT_BYTES]) -> usize {
    let Some(s) = spell_at(spell) else {
        return 0;
    };
    let n = unsafe { resref_text(s.icon_res_ref_ptr(), out) };
    if n > 0 {
        return n;
    }
    let feat = unsafe { s.feat_id() };
    let r = rules();
    if feat == 0 || feat > u32::from(u16::MAX) || r == 0 {
        return 0;
    }
    match unsafe { CNWRules::new(r).rules_get_feat(feat as u16) } {
        Some(f) if f != 0 => unsafe { resref_text(CNWFeat::new(f).icon_res_ref_ptr(), out) },
        _ => 0,
    }
}

/// Metres between two points.
fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    sqrt_f32(dx * dx + dy * dy + dz * dz)
}

fn object_pos_via(id: u32, lookup: impl FnOnce(u32) -> Option<CGameObject>) -> Option<[f32; 3]> {
    if id == OBJECT_INVALID {
        return None;
    }
    let obj = lookup(id)?;
    if obj.is_null() {
        return None;
    }
    let o = unsafe { obj.as_nwc_object() };
    if o.is_null() {
        return None;
    }
    let p = unsafe { o.position() };
    Some([p.x, p.y, p.z])
}

fn object_pos(app: CClientExoApp, id: u32) -> Option<[f32; 3]> {
    object_pos_via(id, |oid| unsafe { app.get_game_object(oid) })
}

/// Lay out, advance the animation and write up to `rows.len()` rows plus their text into `strbuf`.
/// Returns the frame summary and the string bytes the whole snapshot needed (more than `strbuf` holds means
/// some texts came back empty: grow the buffer). `motion` is the UI animation factor (1 = authored speed,
/// 0 = no motion).
pub fn snapshot(layout: &AqLayout, motion: f32, rows: &mut [AqRow], strbuf: &mut [u8]) -> (AqFrame, usize) {
    let mut s = STATE.lock();
    let now = monotonic_ms();
    let dt = if s.last_tick_ms == 0 { 0 } else { now.saturating_sub(s.last_tick_ms).min(MAX_TICK_MS) };
    s.last_tick_ms = now;
    s.last_snapshot_ms = now;
    if s.preview && !s.test_hold {
        let ActionQueueState { demo, demo_model, picks, .. } = &mut *s;
        demo.drive(demo_model, picks, now);
    }
    let preview = s.preview;
    let m = s.shown();
    m.layout(layout);
    m.tick(dt as f32, motion);
    let frame = m.rows(rows);
    let n = (frame.rows as usize).min(rows.len());

    let app_ptr = unsafe { live_exo_app(&APP_MGR_SYM) };
    let app = CClientExoApp::new(app_ptr);
    let player_pos = if app_ptr != 0 {
        let intern = unsafe { app.internal() };
        if !intern.is_null() {
            let pid = unsafe { intern.player_creature_id() };
            object_pos(app, pid)
        } else {
            None
        }
    } else {
        None
    };
    let estimates = K_ESTIMATES.bool_or(true);
    let mut sink = StrSink::new(strbuf);
    let ActionQueueState { text, .. } = &mut *s;

    for row in rows[..n].iter_mut() {
        if !estimates {
            row.flags &= !ROW_HAS_ESTIMATE;
            row.expected_ms = 0;
            row.samples = 0;
            row.progress = 0.0;
        }
        if row.flags & ROW_HISTORY == 0 && app_ptr != 0 && !preview {
            let has_target = row.flags & ROW_HAS_TARGET != 0 && row.target != OBJECT_INVALID;
            let goal = if has_target {
                let p = object_pos(app, row.target);
                if p.is_none() {
                    row.flags |= ROW_TARGET_GONE;
                }
                p
            } else if row.flags & ROW_HAS_POS != 0 {
                Some(row.pos)
            } else {
                None
            };
            if let (Some(me), Some(g)) = (player_pos, goal) {
                row.distance_m = dist(me, g);
                row.flags |= ROW_HAS_DISTANCE;
            }
        }

        let kind = row.kind;
        row.text[TEXT_NAME] = sink.push(text.get_or(key(NS_ACTION_NAME, u32::from(kind)), now, 0, |b| {
            resolve_action_name(kind, b)
        }));
        let spell = if row.flags & ROW_HAS_SPELL != 0 { row.spell } else { NO_SPELL };
        let mut icon = if spell != NO_SPELL {
            sink.push(text.get_or(key(NS_SPELL_ICON, spell), now, 0, |b| resolve_spell_icon(spell, b)))
        } else {
            Default::default()
        };
        if icon.len == 0 {
            icon = sink.push(text.get_or(key(NS_ACTION_ICON, u32::from(kind)), now, 0, |b| {
                resolve_action_icon(kind, b)
            }));
        }
        row.text[TEXT_ICON] = icon;
        if spell != NO_SPELL {
            row.text[TEXT_SPELL] =
                sink.push(text.get_or(key(NS_SPELL_NAME, spell), now, 0, |b| resolve_spell_name(spell, b)));
        }
        let target = row.target;
        if row.flags & ROW_HAS_TARGET != 0 && target != OBJECT_INVALID && app_ptr != 0 {
            row.text[TEXT_TARGET] = sink.push(text.get_or(key(NS_TARGET, target), now, NAME_RETRY_MS, |b| {
                object_name(app_ptr, target, b)
            }));
        }
    }
    (frame, sink.need())
}

/// The keys to cancel, collected under the lock and sent after it drops (the send re-enters the engine).
fn send_cancels(keys: &[(u16, u16)]) -> u32 {
    if keys.is_empty() {
        return 0;
    }
    let Some(cancel) = fns::send_input_cancel_action() else {
        return 0;
    };
    let app = unsafe { live_exo_app(&APP_MGR_SYM) };
    if app == 0 {
        return 0;
    }
    let Some(msg) = (unsafe { CClientExoApp::new(app).get_nwc_message() }) else {
        return 0;
    };
    if msg == 0 {
        return 0;
    }
    for &(kind, group) in keys {
        unsafe { cancel(msg, kind, group) };
    }
    keys.len() as u32
}

/// The keys a cancel marked, sent only when they belong to the live queue: a preview row's cancel
/// animates and reaches nobody.
fn send_unless_preview(preview: bool, keys: &[(u16, u16)]) -> u32 {
    if preview { 0 } else { send_cancels(keys) }
}

/// Ask the server to cancel one queued action (by its type and group, what the stock panel's click sends).
pub fn cancel(id: u32) -> u32 {
    let (preview, key) = {
        let mut s = STATE.lock();
        (s.preview, s.shown().request_cancel(id))
    };
    match key {
        Some(k) => send_unless_preview(preview, &[k]),
        None => 0,
    }
}

/// Cancel a row and everything queued after it, last first.
pub fn cancel_after(id: u32) -> u32 {
    let mut keys = [(0u16, 0u16); QUEUE_CAP];
    let (preview, n) = {
        let mut s = STATE.lock();
        (s.preview, s.shown().cancel_after(id, &mut keys))
    };
    send_unless_preview(preview, &keys[..n])
}

/// Cancel the whole queue, last first.
pub fn cancel_all() -> u32 {
    let mut keys = [(0u16, 0u16); QUEUE_CAP];
    let (preview, n) = {
        let mut s = STATE.lock();
        (s.preview, s.shown().cancel_all(&mut keys))
    };
    send_unless_preview(preview, &keys[..n])
}

pub fn hover(id: u32) {
    STATE.lock().shown().set_hover(id);
}

pub fn press(id: u32) {
    STATE.lock().shown().press(id);
}

pub fn hit_test(x: f32, y: f32) -> u32 {
    STATE.lock().shown().hit_test(x, y)
}

/// Scroll the panel by wheel notches (positive = toward later rows); true when it moved.
pub fn wheel(notches: f32) -> bool {
    STATE.lock().shown().wheel(notches)
}

/// Turn the page by `delta`; true when it turned.
pub fn page_by(delta: i32) -> bool {
    STATE.lock().shown().page_by(delta)
}

pub fn detail(id: u32) -> Option<AqDetail> {
    let mut d = STATE.lock().shown().detail(id)?;
    if !K_ESTIMATES.bool_or(true) {
        d.row.flags &= !ROW_HAS_ESTIMATE;
        d.row.expected_ms = 0;
        d.row.samples = 0;
        d.row.progress = 0.0;
    }
    Some(d)
}

pub fn forget_learned() {
    STATE.lock().model.forget_learned();
}

/// Drop every cached name and icon (a TLK or 2DA override changed).
pub fn invalidate_text() {
    STATE.lock().text.clear();
}

/// Return to the boot state, keeping only whether `init` ran.
pub fn reset_for_test() {
    let mut s = STATE.lock();
    let ready = s.ready;
    *s = ActionQueueState::new();
    s.ready = ready;
}

/// Feed one poll by hand (`now_ms` on the model's clock) and stop the frame poll from overwriting it.
pub fn test_inject(samples: &[AqSample], now_ms: u64) {
    let mut s = STATE.lock();
    s.test_hold = true;
    s.model.ingest(samples, now_ms);
}

/// Advance animation by hand.
pub fn test_tick(dt_ms: f32, motion: f32) {
    STATE.lock().shown().tick(dt_ms, motion);
}

/// Self-check: preview with `picks` instead of the tables' rows, the script held at `now_ms` (the model's
/// clock, from 0) until the next call. Snapshots stop driving it; `test_release` ends the hold.
pub fn test_preview_at(picks: &AqDemoPicks, now_ms: u64) -> bool {
    if !picks.usable() {
        return false;
    }
    let mut s = STATE.lock();
    s.test_hold = true;
    s.picks = *picks;
    let ActionQueueState { demo, demo_model, preview, .. } = &mut *s;
    if !*preview {
        *preview = true;
        demo.start(demo_model, 0);
    }
    demo.drive(demo_model, picks, now_ms);
    true
}

/// Hand the frame poll back to the engine.
pub fn test_release() {
    STATE.lock().test_hold = false;
}

/// Self-check: cache `text` for namespace `ns` (1 action name, 2 action icon, 3 spell name, 4 spell icon,
/// 5 target name) and `id`, so a snapshot carries texts without an engine. False for an unknown namespace.
pub fn test_text(ns: u32, id: u32, text: &[u8]) -> bool {
    if !(NS_ACTION_NAME..=NS_TARGET).contains(&u64::from(ns)) {
        return false;
    }
    let mut s = STATE.lock();
    s.text.put(key(u64::from(ns), id), 0, text);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::services::action_queue::{ROW_CURRENT, ROW_PENDING_CANCEL};

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    #[test]
    fn seeded_text_fills_spans_and_a_short_buffer_reports_the_need() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        assert!(test_text(1, 3, b"Cast Spell"));
        assert!(test_text(2, 3, b"ir_cast"));
        assert!(!test_text(0, 3, b"x"));
        assert!(!test_text(6, 3, b"x"));
        test_inject(&[sample(3, 1, true)], 1000);
        let mut rows = [AqRow::default(); 4];
        let mut small = [0u8; 4];
        let (frame, need) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut small);
        assert_eq!(frame.rows, 1);
        assert_eq!(need, 17, "both texts counted though neither fit");
        assert_eq!(rows[0].text[TEXT_NAME].len, 0);
        let mut big = [0u8; 64];
        let (_, need) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut big);
        assert_eq!(need, 17);
        let name = rows[0].text[TEXT_NAME];
        assert_eq!(&big[name.off as usize..(name.off + name.len) as usize], b"Cast Spell");
        let icon = rows[0].text[TEXT_ICON];
        assert_eq!(&big[icon.off as usize..(icon.off + icon.len) as usize], b"ir_cast");
        reset_for_test();
    }

    fn sample(kind: u16, group: u16, current: bool) -> AqSample {
        AqSample { kind, group, target: OBJECT_INVALID, current: u8::from(current), ..AqSample::default() }
    }

    #[test]
    fn snapshot_lays_out_injected_rows_and_counts_text() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        test_inject(&[sample(3, 1, true), sample(15, 2, false)], 1000);
        let mut rows = [AqRow::default(); 8];
        let mut buf = [0u8; 256];
        let (frame, need) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        assert_eq!(frame.live, 2);
        assert!(frame.rows >= 2);
        assert!(rows[0].flags & ROW_CURRENT != 0);
        // No engine: no names, no distances.
        assert_eq!(need, 0);
        assert_eq!(rows[0].flags & ROW_HAS_DISTANCE, 0);
        reset_for_test();
    }

    #[test]
    fn cancel_marks_rows_even_without_an_engine_to_send_to() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        test_inject(&[sample(3, 1, true), sample(15, 2, false), sample(15, 3, false)], 1000);
        let mut rows = [AqRow::default(); 8];
        let mut buf = [0u8; 64];
        let _ = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        let second = rows[1].id;
        assert_eq!(cancel_after(second), 0, "nothing sent without the engine");
        let _ = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        let pending = rows[..3].iter().filter(|r| r.flags & ROW_PENDING_CANCEL != 0).count();
        assert_eq!(pending, 2);
        reset_for_test();
    }

    #[test]
    fn estimates_knob_default_keeps_detail() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        test_inject(&[sample(3, 1, true)], 1000);
        let mut rows = [AqRow::default(); 4];
        let mut buf = [0u8; 16];
        let _ = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        assert!(detail(rows[0].id).is_some());
        assert!(detail(0xdead_beef).is_none());
        reset_for_test();
    }

    const PICKS: AqDemoPicks = AqDemoPicks { actions: [0, 3, 12, 19], n_actions: 4, spells: [7, 8, 9, 10], n_spells: 4 };

    #[test]
    fn preview_shows_the_script_and_its_cancels_send_nothing() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        test_inject(&[sample(3, 1, true)], 1000);
        assert!(!test_preview_at(&AqDemoPicks::default(), 0), "no rows, no preview");
        assert!(test_preview_at(&PICKS, 300));
        assert!(test_preview_at(&PICKS, 3600));
        let mut rows = [AqRow::default(); 32];
        let mut buf = [0u8; 64];
        let (frame, _) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        assert_eq!(frame.live, 13, "the script's queue, not the injected row");
        let id = rows[1].id;
        assert_eq!(cancel_after(id), 0, "nothing sent");
        let (_, _) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        assert!(rows[1].flags & ROW_PENDING_CANCEL != 0, "the preview row shows the cancel");
        assert!(set_preview(false));
        let (frame, _) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        assert_eq!(frame.live, 1, "back to the live queue");
        reset_for_test();
    }

    #[test]
    fn knob_layout_follows_size_and_text() {
        let l = default_layout(2.0, 0.0);
        assert_eq!((l.cell_px, l.row_h, l.width, l.text_px), (80.0, 64.0, 480.0, 28.0));
        let big = default_layout(1.0, 40.0);
        assert_eq!((big.cell_px, big.row_h, big.width), (40.0, 64.0, 560.0));
        assert_eq!((l.anim_style, l.overflow, l.wrap), (DEFAULT_LAYOUT.anim_style, DEFAULT_LAYOUT.overflow, 0));
        assert_eq!((l.enter_ms, l.exit_ms, l.slide_ms), (DEFAULT_LAYOUT.enter_ms, DEFAULT_LAYOUT.exit_ms, DEFAULT_LAYOUT.slide_ms));
    }

    #[test]
    fn distance_is_euclidean_metres() {
        assert!((dist([0.0, 0.0, 0.0], [3.0, 4.0, 0.0]) - 5.0).abs() < 1e-4);
    }

    #[test]
    fn object_pos_returns_none_for_missing_or_null_game_object() {
        assert_eq!(
            object_pos_via(OBJECT_INVALID, |_| panic!("must not look up OBJECT_INVALID")),
            None
        );
        assert_eq!(object_pos_via(0x1234, |_| None), None);
        assert_eq!(object_pos_via(0x1234, |_| Some(CGameObject::new(0))), None);
    }
}
