//! Live side of the CX active effects panel: polls the stock effect icon buttons
//! (`CPanelPlayerStateBar`) every frame into [`EffectsModel`], resolves names and icons from effecticons.2da
//! and the TLK, sends the stock icon click, and hides the stock bar while the CX panel draws.
//!
//! Engine facts (8193.37-17): `CPanelPlayerStateBar::AddEffect` (Linux 0x79f5a0, Windows rva 0x895340)
//! reads effecticons.2da "Icon" and "StrRef" at row = the icon id, makes a button only when Icon is set,
//! stores the id at `CGuiObject+0x18` and inserts it first (newest first, no dedupe).
//! `SetEffectFlashing` (Linux 0x79f4f0, Windows rva 0x895b40) sets the button's normal animation to
//! "flashing" and nothing sets it back. `HandleEffectIconClick` (Linux 0x79f1a0) sends
//! `NotifyServerAboutGuiEvent(gui, 5, id, OBJECT_INVALID, zero vector)`; [`press`] sends the same.

use cx_core::services::action_queue::OBJECT_INVALID;
use cx_core::services::effects::{
    EF_EST_FROM_FLASH, EF_HAS_ESTIMATE, EF_OVERDUE, EFFECT_CAP, EfDetail, EfFrame, EfLayout, EfRow,
    EfSample, EffectsModel, TEXT_ICON, TEXT_NAME, name_sort_key,
};
use cx_core::services::hud_demo::{EF_DEMO_ITEMS, EfDemo, EfDemoPicks};
use cx_core::services::hud_panel::{AnimStyle, DEFAULT_ICON_PX, ICON_PX_MAX, ICON_PX_MIN, Overflow};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::views::{CGuiButton, CGuiInGame, CGuiObject, CPanelPlayerStateBar};
use crate::platform::clock::monotonic_ms;
use crate::platform::native::c_chars;
use crate::platform::sync::SpinMutex;
use crate::runtime::game_gate;
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::hud::hud_panel::{
    StockHide, StrSink, TEXT_BYTES, TextCache, prettify_label, tlk_text, two_da_int, two_da_string,
    two_dim_arrays,
};
use crate::services::require_syms;
use crate::services::world::map::notify_gui_event;

static K_ENABLED: KnobRef = KnobRef::new(b"activeeffects.enabled");
static K_MODE: KnobRef = KnobRef::new(b"activeeffects.mode");
static K_SORT: KnobRef = KnobRef::new(b"activeeffects.sort");
static K_DIRECTION: KnobRef = KnobRef::new(b"activeeffects.direction");
static K_SIZE: KnobRef = KnobRef::new(b"activeeffects.size");
static K_WRAP: KnobRef = KnobRef::new(b"activeeffects.wrap");
static K_MAX: KnobRef = KnobRef::new(b"activeeffects.max");
static K_OVERFLOW: KnobRef = KnobRef::new(b"activeeffects.overflow");
static K_ANIM: KnobRef = KnobRef::new(b"activeeffects.anim");
static K_ENTER_MS: KnobRef = KnobRef::new(b"activeeffects.enterms");
static K_EXIT_MS: KnobRef = KnobRef::new(b"activeeffects.exitms");
static K_SLIDE_MS: KnobRef = KnobRef::new(b"activeeffects.slidems");
static K_PULSE_MS: KnobRef = KnobRef::new(b"activeeffects.pulsems");
static K_LINGER: KnobRef = KnobRef::new(b"activeeffects.linger");
static K_ESTIMATES: KnobRef = KnobRef::new(b"activeeffects.estimates");
static K_HIDESTOCK: KnobRef = KnobRef::new(b"activeeffects.hidestock");

const PHASE_POST_PRESENT: usize = 2;
const FRAME_PRIORITY: i32 = 59;
const SNAPSHOT_STALE_MS: u64 = 1000;
const MAX_TICK_MS: u64 = 100;
const TEXT_CACHE_SLOTS: usize = 128;
/// effecticons.2da rows the preview scans for ones with an icon and a name.
const PREVIEW_SCAN_ROWS: u32 = 256;
/// `CGuiInGame::HandleEffectIconClick`'s event number for `NotifyServerAboutGuiEvent`.
const GUI_EVENT_EFFECT_ICON_CLICK: i32 = 5;
/// The animation name `SetEffectFlashing` sets.
const FLASHING: &[u8] = b"flashing";

const NS_NAME: u64 = 1;
const NS_ICON: u64 = 2;

const fn key(ns: u64, id: u32) -> u64 {
    (ns << 32) | id as u64
}

const DEFAULT_LAYOUT: EfLayout = EfLayout::DEFAULT;

/// Everything the effects panel keeps between frames.
pub struct EffectsState {
    ready: bool,
    active: bool,
    text_live: bool,
    model: EffectsModel,
    last_tick_ms: u64,
    last_snapshot_ms: u64,
    stock: StockHide,
    text: TextCache<TEXT_CACHE_SLOTS>,
    test_hold: bool,
    /// The panel shows the scripted preview: snapshots, clicks and tooltips use `demo_model` and send nothing.
    preview: bool,
    demo_model: EffectsModel,
    demo: EfDemo,
    picks: EfDemoPicks,
}

impl EffectsState {
    const fn new() -> Self {
        Self {
            ready: false,
            active: false,
            text_live: false,
            model: EffectsModel::new(),
            last_tick_ms: 0,
            last_snapshot_ms: 0,
            stock: StockHide::new(),
            text: TextCache::new(),
            test_hold: false,
            preview: false,
            demo_model: EffectsModel::new(),
            demo: EfDemo::NEW,
            picks: EfDemoPicks { icons: [0; EF_DEMO_ITEMS], sort_keys: [0; EF_DEMO_ITEMS], n: 0 },
        }
    }

    /// The model the panel shows: the preview's while previewing, else the live one.
    fn shown(&mut self) -> &mut EffectsModel {
        if self.preview { &mut self.demo_model } else { &mut self.model }
    }
}

static STATE: SpinMutex<EffectsState> = SpinMutex::new(EffectsState::new());

/// Arm the frame poll.
pub fn init(ctx: &mut HostContext<'_>) -> bool {
    if !require_syms(ctx, &[SymId::AppManager], "EffectsPanel") {
        return false;
    }
    if !ctx.frames.register_native(PHASE_POST_PRESENT, FRAME_PRIORITY, on_frame, 0, "EffectsPanel") {
        ctx.log.info("EffectsPanel: standing down (frame callback not registered) -- the stock effect icons draw");
        return false;
    }
    STATE.lock().ready = true;
    ctx.log.info("EffectsPanel: armed (effect icon poll)");
    true
}

unsafe extern "C" fn on_frame(_ctx: usize) {
    let Some(mut s) = STATE.try_lock() else {
        return;
    };
    frame(&mut s, monotonic_ms());
}

fn frame(s: &mut EffectsState, now: u64) {
    if !s.ready || s.test_hold {
        return;
    }
    let gui = game_gate::in_game_gui() as isize;
    if gui == 0 {
        s.stock.forget();
    }
    let bar = if gui != 0 { unsafe { CGuiInGame::new(gui).player_state_bar() } } else { CPanelPlayerStateBar::new(0) };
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
        s.stock.apply(bar.ptr, false);
        return;
    }
    s.active = true;
    s.text_live = true;

    let mut samples = [EfSample::default(); EFFECT_CAP];
    let mut n = 0usize;
    if !bar.is_null() {
        let count = unsafe { bar.count() };
        let items = unsafe { bar.items() };
        if count > 0 && items != 0 {
            let items = core::ptr::with_exposed_provenance::<isize>(items as usize);
            for i in 0..(count as usize).min(EFFECT_CAP) {
                let btn = unsafe { core::ptr::read_unaligned(items.add(i)) };
                if btn == 0 {
                    continue;
                }
                let icon_id = unsafe { CGuiObject::new(btn).id() };
                let anim = unsafe { CGuiButton::new(btn).normal_anim() };
                let flashing = anim != 0
                    && unsafe { c_chars(core::ptr::with_exposed_provenance::<u8>(anim as usize), 16) }.0 == FLASHING;
                let name = s.text.get_or(key(NS_NAME, icon_id), now, 0, |b| resolve_name(icon_id, b));
                samples[n] = EfSample {
                    icon_id,
                    flashing: u8::from(flashing),
                    _pad: [0; 3],
                    sort_key: name_sort_key(name),
                };
                n += 1;
            }
        }
    }
    s.model.ingest(&samples[..n], now);

    let fresh = s.last_snapshot_ms != 0 && now.saturating_sub(s.last_snapshot_ms) <= SNAPSHOT_STALE_MS;
    s.stock.apply(bar.ptr, fresh && K_HIDESTOCK.bool_or(true));
}

fn resolve_name(icon_id: u32, out: &mut [u8; TEXT_BYTES]) -> usize {
    let t = two_dim_arrays();
    if t.is_null() || icon_id > i32::MAX as u32 {
        return 0;
    }
    let table = unsafe { t.effect_icons() };
    let row = icon_id as i32;
    if let Some(strref) = two_da_int(table, row, b"StrRef")
        && strref > 0
    {
        let n = tlk_text(strref as u32, out);
        if n > 0 {
            return n;
        }
    }
    let mut label = [0u8; TEXT_BYTES];
    let n = two_da_string(table, row, b"Label", &mut label);
    prettify_label(&label[..n], out)
}

fn resolve_icon(icon_id: u32, out: &mut [u8; TEXT_BYTES]) -> usize {
    let t = two_dim_arrays();
    if t.is_null() || icon_id > i32::MAX as u32 {
        return 0;
    }
    two_da_string(unsafe { t.effect_icons() }, icon_id as i32, b"Icon", out)
}

/// The icon resref of effecticons.2da row `icon_id`, NUL-padded; empty when the row has none.
pub fn effect_icon(icon_id: u32) -> [u8; 16] {
    let mut buf = [0u8; TEXT_BYTES];
    let n = resolve_icon(icon_id, &mut buf).min(16);
    let mut out = [0u8; 16];
    out[..n].copy_from_slice(&buf[..n]);
    out
}

/// Text px a layout falls back to when the caller passes none.
const FALLBACK_TEXT_PX: f32 = 14.0;
/// List and Bars rows are at least this many text lines tall, and this many text px wide.
const ROW_TEXT_LINES: f32 = 1.6;
const ROW_TEXT_EMS: f32 = 13.0;

/// A duration knob in ms, never negative.
fn ms_or(k: &KnobRef, fallback: f32) -> f32 {
    k.i32_or(fallback as i32).max(0) as f32
}

/// The layout the knobs ask for at `ui_scale` with text of `text_px` (already at UI scale; 0 = 14 px at
/// scale). Pixels scale with the UI; rows grow with the text; counts and durations do not scale.
pub fn default_layout(ui_scale: f32, text_px: f32) -> EfLayout {
    let scale = if ui_scale > 0.0 { ui_scale } else { 1.0 };
    let text = if text_px > 0.0 { text_px } else { FALLBACK_TEXT_PX * scale };
    let cell = K_SIZE.i32_or(DEFAULT_ICON_PX as i32).clamp(ICON_PX_MIN, ICON_PX_MAX) as f32 * scale;
    EfLayout {
        mode: K_MODE.i32_or(DEFAULT_LAYOUT.mode as i32).max(0) as u32,
        sort: K_SORT.i32_or(DEFAULT_LAYOUT.sort as i32).max(0) as u32,
        direction: K_DIRECTION.i32_or(DEFAULT_LAYOUT.direction as i32).max(0) as u32,
        cell_px: cell,
        row_h: (cell * 0.875).max(text * ROW_TEXT_LINES),
        gap: DEFAULT_LAYOUT.gap * scale,
        width: (DEFAULT_LAYOUT.width * scale).max(text * ROW_TEXT_EMS),
        wrap: K_WRAP.i32_or(DEFAULT_LAYOUT.wrap as i32).max(0) as u32,
        max_visible: K_MAX.i32_or(DEFAULT_LAYOUT.max_visible as i32).max(0) as u32,
        linger_ms: K_LINGER.i32_or(DEFAULT_LAYOUT.linger_ms as i32).max(0) as u32,
        overflow: Overflow::from_u32(K_OVERFLOW.i32_or(DEFAULT_LAYOUT.overflow as i32).max(0) as u32) as u32,
        anim_style: AnimStyle::from_u32(K_ANIM.i32_or(DEFAULT_LAYOUT.anim_style as i32).max(0) as u32) as u32,
        enter_ms: ms_or(&K_ENTER_MS, DEFAULT_LAYOUT.enter_ms),
        exit_ms: ms_or(&K_EXIT_MS, DEFAULT_LAYOUT.exit_ms),
        slide_ms: ms_or(&K_SLIDE_MS, DEFAULT_LAYOUT.slide_ms),
        pulse_ms: ms_or(&K_PULSE_MS, DEFAULT_LAYOUT.pulse_ms),
        text_px: text,
        room: [0.0; 4],
        _pad: 0,
    }
}

/// effecticons.2da rows worth showing in the preview: an icon and a name from the TLK. The first
/// `EF_DEMO_ITEMS` (row 0 is the table's blank).
fn pick_icons(out: &mut EfDemoPicks) {
    out.n = 0;
    let mut buf = [0u8; TEXT_BYTES];
    for row in 1..PREVIEW_SCAN_ROWS {
        if out.n as usize >= out.icons.len() {
            break;
        }
        if resolve_icon(row, &mut buf) == 0 {
            continue;
        }
        let t = two_dim_arrays();
        let Some(strref) = (if t.is_null() { None } else { two_da_int(unsafe { t.effect_icons() }, row as i32, b"StrRef") })
            .filter(|&r| r > 0)
        else {
            continue;
        };
        let n = tlk_text(strref as u32, &mut buf);
        if n == 0 {
            continue;
        }
        out.icons[out.n as usize] = row;
        out.sort_keys[out.n as usize] = name_sort_key(&buf[..n]);
        out.n += 1;
    }
}

/// Turn the scripted preview on or off. Turning it on picks real rows from effecticons.2da (first time, or
/// when the last try found none); returns false when there are none, and the preview stays off. Runs on the
/// game thread (it reads the tables).
pub fn set_preview(on: bool) -> bool {
    let mut s = STATE.lock();
    if !on {
        s.preview = false;
        s.demo_model.reset();
        return true;
    }
    if !s.picks.usable() {
        let mut p = EfDemoPicks::default();
        pick_icons(&mut p);
        s.picks = p;
    }
    if !s.picks.usable() {
        return false;
    }
    if !s.preview {
        s.preview = true;
        let now = monotonic_ms();
        let EffectsState { demo, demo_model, .. } = &mut *s;
        demo.start(demo_model, now);
    }
    true
}

fn strip_estimate(row: &mut EfRow) {
    row.flags &= !(EF_HAS_ESTIMATE | EF_EST_FROM_FLASH | EF_OVERDUE);
    row.remaining_ms = 0;
    row.expected_ms = 0;
    row.samples = 0;
    row.progress = 0.0;
}

/// Lay out, advance the animation and write up to `rows.len()` rows plus their text into `strbuf`; returns
/// the frame summary and the string bytes the snapshot needed. `motion` is the UI animation factor.
pub fn snapshot(layout: &EfLayout, motion: f32, rows: &mut [EfRow], strbuf: &mut [u8]) -> (EfFrame, usize) {
    let mut s = STATE.lock();
    let now = monotonic_ms();
    let dt = if s.last_tick_ms == 0 { 0 } else { now.saturating_sub(s.last_tick_ms).min(MAX_TICK_MS) };
    s.last_tick_ms = now;
    s.last_snapshot_ms = now;
    if s.preview && !s.test_hold {
        let EffectsState { demo, demo_model, picks, .. } = &mut *s;
        demo.drive(demo_model, picks, now);
    }
    let m = s.shown();
    m.layout(layout);
    m.tick(dt as f32, motion);
    let frame = m.rows(rows);
    let n = (frame.rows as usize).min(rows.len());
    let estimates = K_ESTIMATES.bool_or(true);
    let mut sink = StrSink::new(strbuf);
    let EffectsState { text, .. } = &mut *s;
    for row in rows[..n].iter_mut() {
        if !estimates {
            strip_estimate(row);
        }
        let id = row.icon_id;
        row.text[TEXT_NAME] = sink.push(text.get_or(key(NS_NAME, id), now, 0, |b| resolve_name(id, b)));
        row.text[TEXT_ICON] = sink.push(text.get_or(key(NS_ICON, id), now, 0, |b| resolve_icon(id, b)));
    }
    (frame, sink.need())
}

/// Set the hidden icon ids (the `activeeffects.hidden` text); returns how many were kept.
pub fn set_hidden(list: &[u8]) -> u32 {
    STATE.lock().model.set_hidden(list) as u32
}

pub fn hover(id: u32) {
    STATE.lock().shown().set_hover(id);
}

/// Press a row: animate it and send the stock icon click to the server (not for a preview row). Returns the
/// icon id, or 0.
pub fn press(id: u32) -> u32 {
    let (preview, icon) = {
        let mut s = STATE.lock();
        (s.preview, s.shown().press(id))
    };
    let Some(icon) = icon else {
        return 0;
    };
    if preview {
        return icon;
    }
    let gui = game_gate::in_game_gui() as isize;
    if gui != 0 && icon <= i32::MAX as u32 {
        let _ = notify_gui_event(gui, GUI_EVENT_EFFECT_ICON_CLICK, icon as i32, OBJECT_INVALID);
    }
    icon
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

pub fn detail(id: u32) -> Option<EfDetail> {
    let mut d = STATE.lock().shown().detail(id)?;
    if !K_ESTIMATES.bool_or(true) {
        strip_estimate(&mut d.row);
    }
    Some(d)
}

pub fn forget_learned() {
    STATE.lock().model.forget_learned();
}

/// Drop every cached name and icon.
pub fn invalidate_text() {
    STATE.lock().text.clear();
}

/// Return to the boot state, keeping only whether `init` ran.
pub fn reset_for_test() {
    let mut s = STATE.lock();
    let ready = s.ready;
    *s = EffectsState::new();
    s.ready = ready;
}

/// Feed one poll by hand (newest first, `now_ms` on the model's clock); the frame poll stops overwriting it.
pub fn test_inject(samples: &[EfSample], now_ms: u64) {
    let mut s = STATE.lock();
    s.test_hold = true;
    s.model.ingest(samples, now_ms);
}

pub fn test_tick(dt_ms: f32, motion: f32) {
    STATE.lock().shown().tick(dt_ms, motion);
}

/// Self-check: preview with `picks` instead of the table's rows, the script held at `now_ms` (the model's
/// clock, from 0) until the next call. Snapshots stop driving it; `test_release` ends the hold.
pub fn test_preview_at(picks: &EfDemoPicks, now_ms: u64) -> bool {
    if !picks.usable() {
        return false;
    }
    let mut s = STATE.lock();
    s.test_hold = true;
    s.picks = *picks;
    let EffectsState { demo, demo_model, preview, .. } = &mut *s;
    if !*preview {
        *preview = true;
        demo.start(demo_model, 0);
    }
    demo.drive(demo_model, picks, now_ms);
    true
}

pub fn test_release() {
    STATE.lock().test_hold = false;
}

/// Self-check: cache `text` for namespace `ns` (1 effect name, 2 icon resref) and icon `id`, so a snapshot
/// carries texts without an engine. False for an unknown namespace.
pub fn test_text(ns: u32, id: u32, text: &[u8]) -> bool {
    if !(NS_NAME..=NS_ICON).contains(&u64::from(ns)) {
        return false;
    }
    STATE.lock().text.put(key(u64::from(ns), id), 0, text);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    fn sample(icon_id: u32) -> EfSample {
        EfSample { icon_id, ..EfSample::default() }
    }

    #[test]
    fn snapshot_lays_out_injected_icons() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        test_inject(&[sample(27), sample(1)], 1000);
        let mut rows = [EfRow::default(); 8];
        let mut buf = [0u8; 128];
        let (frame, need) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        assert_eq!(frame.live, 2);
        assert_eq!(frame.rows, 2);
        assert_eq!(need, 0, "no engine, no text");
        reset_for_test();
    }

    #[test]
    fn hidden_ids_leave_the_layout_and_press_reports_the_icon() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        assert_eq!(set_hidden(b"27, x, 5"), 2);
        test_inject(&[sample(27), sample(1)], 1000);
        let mut rows = [EfRow::default(); 8];
        let mut buf = [0u8; 16];
        let (frame, _) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        assert_eq!(frame.hidden, 1);
        let shown: u32 = rows[..frame.rows as usize].iter().filter(|r| r.icon_id == 1).map(|r| r.id).sum();
        assert_ne!(shown, 0);
        assert_eq!(press(shown), 1);
        assert_eq!(press(0xdead_beef), 0);
        reset_for_test();
    }

    #[test]
    fn seeded_text_fills_spans_and_a_short_buffer_reports_the_need() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        assert!(test_text(1, 27, b"Haste"));
        assert!(test_text(2, 27, b"ief_haste"));
        assert!(!test_text(3, 27, b"x"));
        test_inject(&[sample(27)], 1000);
        let mut rows = [EfRow::default(); 4];
        let mut small = [0u8; 2];
        let (frame, need) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut small);
        assert_eq!(frame.rows, 1);
        assert_eq!(need, 14);
        assert_eq!(rows[0].text[TEXT_NAME].len, 0);
        let mut big = [0u8; 32];
        let (_, need) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut big);
        assert_eq!(need, 14);
        let name = rows[0].text[TEXT_NAME];
        assert_eq!(&big[name.off as usize..(name.off + name.len) as usize], b"Haste");
        reset_for_test();
    }

    #[test]
    fn knob_layout_falls_back_to_defaults_and_scales() {
        let l = default_layout(2.0, 0.0);
        assert_eq!((l.cell_px, l.row_h, l.text_px), (80.0, 70.0, 28.0));
        assert_eq!(l.direction, cx_core::services::hud_panel::DEFAULT_DIRECTION as u32);
        assert_eq!((l.linger_ms, l.wrap, l.max_visible), (2000, 8, 0));
        assert_eq!(l.pulse_ms, DEFAULT_LAYOUT.pulse_ms);
        let big = default_layout(1.0, 30.0);
        assert_eq!((big.row_h, big.width), (48.0, 390.0));
    }

    #[test]
    fn preview_icons_press_without_sending_and_ignore_the_live_list() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        test_inject(&[sample(27)], 1000);
        let picks = EfDemoPicks {
            icons: core::array::from_fn(|i| i as u32 + 40),
            sort_keys: [0; EF_DEMO_ITEMS],
            n: EF_DEMO_ITEMS as u32,
        };
        assert!(!test_preview_at(&EfDemoPicks::default(), 0));
        assert!(test_preview_at(&picks, 300));
        assert!(test_preview_at(&picks, 3000));
        let mut rows = [EfRow::default(); 16];
        let mut buf = [0u8; 16];
        let (frame, _) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        assert_eq!(frame.live, 11);
        assert!(rows[..frame.rows as usize].iter().all(|r| r.icon_id >= 40));
        assert_eq!(press(rows[0].id), rows[0].icon_id, "animates and reports the icon, sends nothing");
        assert!(set_preview(false));
        let (frame, _) = snapshot(&DEFAULT_LAYOUT, 0.0, &mut rows, &mut buf);
        assert_eq!(frame.live, 1);
        reset_for_test();
    }
}
