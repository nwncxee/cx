//! Verus-verified UI frame host, pointer-grab state machine, draw-list/vertex-batch capacity &
//! bounds, window placement clamping & serialization roundtrip, GUI frame ordering, load-screen
//! layout, menu-gear/attention/theme-transition state machines, and `EngineTtfGuard` validation
//! (`managed/Ui/UiHostService.cs`, `UiHost.cs`, `EngineTtfGuard.cs`, `Window.cs`,
//! `WindowPlacement.cs`, `UiDrawList.cs`, `VertexBatch.cs`, `QuadVerts.cs`, `GuiFrame.cs`,
//! `LoadScreen.cs`, `MenuGear.cs`, `GearAttention.cs`, `ThemeTransition.cs`).

use crate::math::{cos_f32, round_ties_even_f32, sin_f32, sqrt_f32};
use crate::math::exp_f32;
use crate::ui::arbiter::{LAYER_ABOVE_NUI, LAYER_BELOW_NUI, LAYER_POPUP, LAYER_UNDER_GUI};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ---------------------------------------------------------------------------
// Shared Constants
// ---------------------------------------------------------------------------

/// Pointer-grab button slots (SDL buttons 0..7).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_SLOTS: usize = 8;

/// Sentinel for an unoccupied pointer-grab slot.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_WINDOW_ID: u32 = 0;

/// Interleaved floats per vertex in `VertexBatch` / `UiDrawList`: `(x, y, u, v, r, g, b, a)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VERTEX_FLOATS: usize = 8;

/// Vertices emitted for one axis-aligned or arbitrary quad (two triangles).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUAD_VERTS: usize = 6;

/// Floats emitted for one quad (`6 * 8 = 48`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUAD_FLOATS: usize = 48;

/// Vertices emitted for one triangle.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRI_VERTS: usize = 3;

/// Maximum quads in a nine-slice draw (3x3 grid).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NINE_SLICE_MAX_QUADS: usize = 9;

/// Maximum floats emitted by one nine-slice draw (`9 * 48 = 432`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NINE_SLICE_MAX_FLOATS: usize = 432;

/// Upper bound on vertices in a single draw list (`1 << 24`), preventing `verts * 8` overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_DRAW_VERTS: usize = 16_777_216;

/// `UiDrawKind::IconPlt` discriminant — PLT commands carry per-command rows and never merge.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_KIND_ICON_PLT: u8 = 4;

/// Maximum window placement coordinate / extent (`WindowPlacement.RectMax = 16384f`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEMENT_RECT_MAX: i32 = 16_384;

/// Minimum viewport-derived maximum axis size (`WindowPlacement.ResolveSize` floor of 80px).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEMENT_MIN_MAX_AXIS: i32 = 80;

/// Fixed byte size of a serialized `PlacementRecord`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLACEMENT_WIRE_LEN: usize = 12;

/// `GuiFrame` step tags (bottom-to-top 2D render order).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_STEP_UNDER_GUI: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_STEP_PANELS: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_STEP_BELOW_NUI: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_STEP_NUI: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_STEP_ABOVE_NUI: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_STEP_POPUP: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GUI_STEP_OVERLAYS: u8 = 6;

/// `Window.CursorAt` built-in chrome cursor picks (matching `CursorKind` enum discriminants).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHROME_CURSOR_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHROME_CURSOR_MOVE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHROME_CURSOR_RESIZE: u8 = 2;

/// `MenuGear` click routing actions (`UiHostService.OnGearButton`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GEAR_ACT_PASS_THROUGH: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GEAR_ACT_SWALLOW: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GEAR_ACT_OPEN_PANEL: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GEAR_ACT_RESUME_OPTIONS: u8 = 3;

/// Maximum dt accepted by `MenuGear.Tick` in microseconds (`0.1 s = 100_000 us`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GEAR_MAX_DT_US: i64 = 100_000;

/// Full circle `2 * pi` in milliradians (`6283`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAU_MRAD: i32 = 6_283;

/// Maximum distinct owners tracked simultaneously by `GearAttentionQueue`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ATTENTION_REASONS: usize = 32;

/// `ThemeTransition` sweep duration in microseconds (`0.45 s = 450_000 us`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const THEME_DURATION_US: i64 = 450_000;

/// `ThemeTransition` minimum / maximum feather width in px.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const THEME_MIN_FEATHER_PX: i32 = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const THEME_MAX_FEATHER_PX: i32 = 64;

/// Basis points denominator (`100% = 10_000 bps`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BPS_ONE: i32 = 10_000;

/// `EngineTtfGuard` IEEE 754 `f32` bit pattern for `MaxEngineFontPx = 1024.0f32` (`0x4480_0000`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ENGINE_FONT_PX_BITS: u32 = 0x4480_0000;

/// `EngineTtfGuard` maximum codepoint count accepted in one `CAuroraTTFTexture::Load` call.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ENGINE_CODEPOINTS: i32 = 65_536;

/// Minimum SFNT offset-table size in bytes (12-byte header).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_TTF_RES_BYTES: i32 = 12;

/// Maximum untrusted `.ttf` resource size accepted (`16 MiB`, matching `var_font::MAX_UNTRUSTED_FONT_BYTES`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TTF_RES_BYTES: i32 = 16_777_216;

/// `EngineTtfGuard` outcomes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TTF_ACT_REFUSE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TTF_ACT_ALLOW_VALIDATED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TTF_ACT_ALLOW_UNVALIDATED: u8 = 2;

/// `UiHostService.ResizeTick` schedule actions.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESIZE_ACT_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESIZE_ACT_ARM: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESIZE_ACT_HALVE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESIZE_ACT_RESTORE: u8 = 3;

/// `MenuGear` float constants matching `managed/Ui/MenuGear.cs`.
pub const GEAR_INSET_PX: f32 = 24.0;
pub const GEAR_FACE_PX: f32 = 100.0;
pub const GEAR_SPIN_RATE: f32 = 1.2;
pub const GEAR_SETTLE: f32 = 8.0;
pub const GEAR_IDLE_R: f32 = 0.86;
pub const GEAR_IDLE_G: f32 = 0.76;
pub const GEAR_IDLE_B: f32 = 0.56;
pub const GEAR_IDLE_A: f32 = 0.85;
pub const GEAR_BADGE_FRAC: f32 = 0.36;
pub const GEAR_BADGE_AT_X: f32 = 0.84;
pub const GEAR_BADGE_AT_Y: f32 = 0.16;
pub const GEAR_MARK_FRAC: f32 = 0.62;

/// `ThemeTransition` float constants matching `managed/Ui/ThemeTransition.cs`.
pub const THEME_DURATION_SEC: f32 = 0.45;
pub const THEME_POINTER_FRESH_SEC: f32 = 0.35;
pub const THEME_PEAK_GLOW: f32 = 0.38;
pub const THEME_MIN_FEATHER_F32: f32 = 24.0;
pub const THEME_MAX_FEATHER_F32: f32 = 64.0;
pub const THEME_FEATHER_FRAC: f32 = 0.045;

// ---------------------------------------------------------------------------
// Core Data Types (`#[repr(C)]` for FFI + Verus external type specs)
// ---------------------------------------------------------------------------

/// Per-SDL-button pointer-grab slot table (`UiHost.PointerGrabState`).
/// `0` (`NO_WINDOW_ID`) marks an empty slot; non-zero identifies a live window handle.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PointerGrabSlots {
    pub slots: [u32; GRAB_SLOTS],
}

/// Result of planning a vertex append in `UiDrawList.Add`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DrawAppendPlan {
    pub clamped_verts: usize,
    pub add_floats: usize,
    pub first_vert: usize,
    pub new_vert_n: usize,
    pub new_cap: usize,
    pub need_resize: u8,
    pub dirty_full: u8,
    pub _pad: [u8; 6],
}

/// Serialized integer window placement record (`0..=16384` screen coords/dims).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PlacementRecord {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    pub placed: u8,
    pub has_w: u8,
    pub has_h: u8,
    pub _pad: u8,
}

/// Ordered queue of distinct attention reason owners (`GearAttention`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct GearAttentionQueue {
    pub owners: [u64; MAX_ATTENTION_REASONS],
    pub len: usize,
}

/// Computed `GameGate` predicate flags (`UiHostService.RefreshGate`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GameGateFlags {
    pub in_module: bool,
    pub in_world: bool,
    pub in_game: bool,
    pub at_main_menu: bool,
    pub options_open: bool,
    pub screen_fade: bool,
}

/// One interleaved UI vertex matching `CX.Ui.ShadedVertex` (8 `f32` = 32 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ShadedVertex {
    pub x: f32,
    pub y: f32,
    pub u: f32,
    pub v: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

/// Six vertices of one quad matching `CX.Ui.QuadVerts` (48 `f32` = 192 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct QuadVerts {
    pub verts: [ShadedVertex; QUAD_VERTS],
}

/// Draw command state compared by `UiDrawList.SameState`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct UiCmdState {
    pub kind: u8,
    pub sampler: u8,
    pub clip: u8,
    pub occl: u8,
    pub circle_clip: u8,
    pub _pad0: [u8; 3],
    pub tex: u32,
    pub pal: u32,
    pub alpha: f32,
    pub off_x: f32,
    pub off_y: f32,
    pub u1: f32,
    pub v0: f32,
    pub cx: i32,
    pub cy: i32,
    pub cw: i32,
    pub ch: i32,
    pub hidden: f32,
    pub wx: f32,
    pub wy: f32,
    pub wz: f32,
    pub ax: f32,
    pub ay: f32,
    pub circle_x: f32,
    pub circle_y: f32,
    pub circle_r: f32,
}

/// Runtime floating-point state for `MenuGear`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MenuGearState {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub angle: f32,
    pub spin: f32,
    pub bright: f32,
    pub hovered: u8,
    pub _pad: [u8; 3],
}

/// Runtime state for `ThemeTransition`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ThemeTransitionState {
    pub start_ticks: i64,
    pub pointer_ticks: i64,
    pub snap_w: i32,
    pub snap_h: i32,
    pub suppress_depth: u32,
    pub origin_x: f32,
    pub origin_y: f32,
    pub accent_r: f32,
    pub accent_g: f32,
    pub accent_b: f32,
    pub pointer_x: f32,
    pub pointer_y: f32,
    pub live: u8,
    pub pending_capture: u8,
    pub revealing: u8,
    pub server_held: u8,
    pub origin_from_pointer: u8,
    pub has_pointer: u8,
    pub _pad: [u8; 2],
}

/// One sampled reveal frame matching `ThemeTransition.Frame`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ThemeTransitionFrame {
    pub origin_x: f32,
    pub origin_y: f32,
    pub radius: f32,
    pub feather: f32,
    pub accent_r: f32,
    pub accent_g: f32,
    pub accent_b: f32,
    pub glow_alpha: f32,
}

/// Computed layout metrics for `LoadScreen.Rebake`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LoadScreenLayout {
    pub bar_w: f32,
    pub bar_h: f32,
    pub bar_x0: f32,
    pub bar_y0: f32,
    pub caption_y: f32,
    pub outline: f32,
    pub skip_y: f32,
    pub skip_x0: f32,
    pub skip_x1: f32,
    pub skip_y0: f32,
    pub skip_y1: f32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExPointerGrabSlots(PointerGrabSlots);

    #[verifier::external_type_specification]
    pub struct ExDrawAppendPlan(DrawAppendPlan);

    #[verifier::external_type_specification]
    pub struct ExPlacementRecord(PlacementRecord);

    #[verifier::external_type_specification]
    pub struct ExGearAttentionQueue(GearAttentionQueue);

    #[verifier::external_type_specification]
    pub struct ExGameGateFlags(GameGateFlags);

    // ---- PointerGrabSlots specs ----

    pub open spec fn spec_grab_slot(slots: Seq<u32>, i: int) -> u32 {
        slots[i]
    }

    pub open spec fn spec_grab_any(g: &PointerGrabSlots) -> bool {
        exists|i: int| 0 <= i < (GRAB_SLOTS as int) && #[trigger] spec_grab_slot(g.slots@, i) != NO_WINDOW_ID
    }

    pub open spec fn spec_bit_set(mask: u8, i: int) -> bool {
        (mask & (1u8 << (i as u8))) != 0
    }

    pub open spec fn spec_unvisited_occupied(g: &PointerGrabSlots, visited: u8, i: int) -> bool {
        0 <= i < (GRAB_SLOTS as int)
            && spec_grab_slot(g.slots@, i) != NO_WINDOW_ID
            && !spec_bit_set(visited, i)
    }

    // ---- PlacementRecord specs ----

    pub open spec fn spec_placement_wf(r: PlacementRecord) -> bool {
        r.x <= PLACEMENT_RECT_MAX as u16
            && r.y <= PLACEMENT_RECT_MAX as u16
            && r.w <= PLACEMENT_RECT_MAX as u16
            && r.h <= PLACEMENT_RECT_MAX as u16
            && r.placed <= 1
            && r.has_w <= 1
            && r.has_h <= 1
            && r._pad == 0
    }

    // ---- GearAttentionQueue specs ----

    pub open spec fn spec_attn_slot(owners: Seq<u64>, i: int) -> u64 {
        owners[i]
    }

    pub open spec fn spec_attn_wf(q: &GearAttentionQueue) -> bool {
        q.len <= MAX_ATTENTION_REASONS
            && (forall|i: int| 0 <= i < (q.len as int) ==> #[trigger] spec_attn_slot(q.owners@, i) != 0)
            && (forall|i: int, j: int|
                0 <= i < j < (q.len as int) ==>
                    #[trigger] spec_attn_slot(q.owners@, i) != #[trigger] spec_attn_slot(q.owners@, j))
    }

    pub open spec fn spec_attn_contains(q: &GearAttentionQueue, owner: u64) -> bool {
        exists|i: int| 0 <= i < (q.len as int) && #[trigger] spec_attn_slot(q.owners@, i) == owner
    }

    // ---- EngineTtfGuard specs ----

    pub open spec fn spec_f32_bits_positive_finite_le_1024(bits: u32) -> bool {
        bits > 0u32 && bits <= MAX_ENGINE_FONT_PX_BITS
    }

    pub open spec fn spec_window_layer(
        base_layer: u8,
        under_screen_fade: bool,
        drop_under_gui: bool,
        raise_above_nui: bool,
    ) -> u8 {
        if under_screen_fade || drop_under_gui {
            LAYER_UNDER_GUI
        } else if raise_above_nui {
            LAYER_ABOVE_NUI
        } else {
            base_layer
        }
    }
}

// ---------------------------------------------------------------------------
// 1. Pointer-Grab Slot State Machine (Verus-verified)
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !spec_grab_any(&r),
        forall|i: int| 0 <= i < (GRAB_SLOTS as int) ==> #[trigger] spec_grab_slot(r.slots@, i) == NO_WINDOW_ID,
))]
pub const fn grab_slots_new() -> PointerGrabSlots {
    PointerGrabSlots {
        slots: [NO_WINDOW_ID; GRAB_SLOTS],
    }
}

impl PointerGrabSlots {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        grab_slots_new()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == spec_grab_any(self),
    ))]
    pub fn any(&self) -> bool {
        let mut i: usize = 0;
        while i < GRAB_SLOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= GRAB_SLOTS,
                    forall|k: int| 0 <= k < (i as int) ==> #[trigger] spec_grab_slot(self.slots@, k) == NO_WINDOW_ID,
                ]);
                verus_builtin::decreases(GRAB_SLOTS - i);
            });
            if self.slots[i] != NO_WINDOW_ID {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(spec_grab_slot(self.slots@, i as int) != NO_WINDOW_ID);
                }
                return true;
            }
            i += 1;
        }
        false
    }

    /// Assign button slot `button` to `win_id`. Rejects out-of-range buttons or `NO_WINDOW_ID`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <==> (button < GRAB_SLOTS && win_id != NO_WINDOW_ID),
            r ==> spec_grab_slot(final(self).slots@, button as int) == win_id,
            r ==> spec_grab_any(final(self)),
            r ==> (forall|i: int| 0 <= i < (GRAB_SLOTS as int) && i != (button as int)
                ==> #[trigger] spec_grab_slot(final(self).slots@, i) == spec_grab_slot(old(self).slots@, i)),
            !r ==> final(self).slots@ == old(self).slots@,
    ))]
    pub fn set(&mut self, button: usize, win_id: u32) -> bool {
        if button >= GRAB_SLOTS || win_id == NO_WINDOW_ID {
            return false;
        }
        self.slots[button] = win_id;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(spec_grab_slot(self.slots@, button as int) != NO_WINDOW_ID);
        }
        true
    }

    /// Take and clear button slot `button`, returning the previous window id (or `NO_WINDOW_ID`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            button >= GRAB_SLOTS ==> (r == NO_WINDOW_ID && final(self).slots@ == old(self).slots@),
            button < GRAB_SLOTS ==> (
                r == spec_grab_slot(old(self).slots@, button as int)
                && spec_grab_slot(final(self).slots@, button as int) == NO_WINDOW_ID
                && (forall|i: int| 0 <= i < (GRAB_SLOTS as int) && i != (button as int)
                    ==> #[trigger] spec_grab_slot(final(self).slots@, i) == spec_grab_slot(old(self).slots@, i))
            ),
    ))]
    pub fn take(&mut self, button: usize) -> u32 {
        if button >= GRAB_SLOTS {
            return NO_WINDOW_ID;
        }
        let prev = self.slots[button];
        self.slots[button] = NO_WINDOW_ID;
        prev
    }

    /// Clear every slot pointing at `win_id` (stale-owner removal on window unregister).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            forall|i: int| 0 <= i < (GRAB_SLOTS as int) && old(self).slots@[i] == win_id
                ==> final(self).slots@[i] == NO_WINDOW_ID,
            forall|i: int| 0 <= i < (GRAB_SLOTS as int) && old(self).slots@[i] != win_id
                ==> final(self).slots@[i] == old(self).slots@[i],
            win_id != NO_WINDOW_ID ==> (
                forall|i: int| 0 <= i < (GRAB_SLOTS as int)
                    ==> final(self).slots@[i] != win_id
            ),
    ))]
    pub fn clear_window(&mut self, win_id: u32) {
        let mut i: usize = 0;
        while i < GRAB_SLOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= GRAB_SLOTS,
                    forall|k: int| 0 <= k < (i as int) && old(self).slots@[k] == win_id
                        ==> self.slots@[k] == NO_WINDOW_ID,
                    forall|k: int| 0 <= k < (i as int) && old(self).slots@[k] != win_id
                        ==> self.slots@[k] == old(self).slots@[k],
                    forall|k: int| (i as int) <= k < (GRAB_SLOTS as int)
                        ==> self.slots@[k] == old(self).slots@[k],
                ]);
                verus_builtin::decreases(GRAB_SLOTS - i);
            });
            if self.slots[i] == win_id {
                self.slots[i] = NO_WINDOW_ID;
            }
            i += 1;
        }
    }

    /// Clear all pointer-grab slots.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            !spec_grab_any(final(self)),
            forall|i: int| 0 <= i < (GRAB_SLOTS as int) ==> final(self).slots@[i] == NO_WINDOW_ID,
    ))]
    pub fn clear(&mut self) {
        let mut i: usize = 0;
        while i < GRAB_SLOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= GRAB_SLOTS,
                    forall|k: int| 0 <= k < (i as int) ==> self.slots@[k] == NO_WINDOW_ID,
                ]);
                verus_builtin::decreases(GRAB_SLOTS - i);
            });
            self.slots[i] = NO_WINDOW_ID;
            i += 1;
        }
    }

    /// Pick the highest-`order` unvisited grabbing slot and mark all slots sharing its `win_id`
    /// as visited in the returned bitmask. Returns `None` iff no unvisited grabbing slot remains.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            match r {
                Some((best, next_visited)) => {
                    &&& best < GRAB_SLOTS
                    &&& spec_unvisited_occupied(self, visited, best as int)
                    &&& (forall|j: int| spec_unvisited_occupied(self, visited, j)
                        ==> orders@[best as int] >= orders@[j])
                    &&& spec_bit_set(next_visited, best as int)
                    &&& (forall|j: int| 0 <= j < (GRAB_SLOTS as int) && spec_bit_set(visited, j)
                        ==> spec_bit_set(next_visited, j))
                    &&& (forall|j: int| 0 <= j < (GRAB_SLOTS as int)
                        && spec_grab_slot(self.slots@, j) == spec_grab_slot(self.slots@, best as int)
                        ==> spec_bit_set(next_visited, j))
                }
                None => forall|j: int| !spec_unvisited_occupied(self, visited, j),
            }
    ))]
    pub fn next_dispatch_slot(&self, orders: &[i32; GRAB_SLOTS], visited: u8) -> Option<(usize, u8)> {
        let mut found = false;
        let mut best: usize = 0;
        let mut best_order: i32 = i32::MIN;
        let mut i: usize = 0;
        while i < GRAB_SLOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= GRAB_SLOTS,
                    found ==> (best < i && spec_unvisited_occupied(self, visited, best as int) && best_order == orders@[best as int]),
                    found ==> (forall|j: int| 0 <= j < (i as int) && spec_unvisited_occupied(self, visited, j)
                        ==> best_order >= orders@[j]),
                    !found ==> (forall|j: int| 0 <= j < (i as int) ==> !spec_unvisited_occupied(self, visited, j)),
                ]);
                verus_builtin::decreases(GRAB_SLOTS - i);
            });
            let bit: u8 = 1u8 << (i as u8);
            if (visited & bit) == 0 && self.slots[i] != NO_WINDOW_ID {
                let ord = orders[i];
                if !found || ord > best_order {
                    found = true;
                    best = i;
                    best_order = ord;
                }
            }
            i += 1;
        }
        if !found {
            return None;
        }
        let target_win = self.slots[best];
        let mut next_visited = visited;
        let mut k: usize = 0;
        while k < GRAB_SLOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= GRAB_SLOTS,
                    best < GRAB_SLOTS,
                    target_win == spec_grab_slot(self.slots@, best as int),
                    forall|j: int| 0 <= j < (GRAB_SLOTS as int) && spec_bit_set(visited, j)
                        ==> spec_bit_set(next_visited, j),
                    forall|j: int| 0 <= j < (k as int) && spec_grab_slot(self.slots@, j) == target_win
                        ==> spec_bit_set(next_visited, j),
                ]);
                verus_builtin::decreases(GRAB_SLOTS - k);
            });
            if self.slots[k] == target_win {
                let bit: u8 = 1u8 << (k as u8);
                let prev = next_visited;
                next_visited = prev | bit;
                #[cfg(verus_keep_ghost)]
                proof! {
                    let kb: u8 = k as u8;
                    assert(((prev | bit) & (1u8 << kb)) != 0) by (bit_vector)
                        requires
                            kb < 8u8,
                            bit == 1u8 << kb;
                    assert(spec_bit_set(next_visited, k as int));
                    assert forall|j: int| 0 <= j < 8 && spec_bit_set(prev, j)
                        implies spec_bit_set(next_visited, j) by {
                        let jb: u8 = j as u8;
                        assert(((prev | bit) & (1u8 << jb)) != 0) by (bit_vector)
                            requires
                                jb < 8u8,
                                (prev & (1u8 << jb)) != 0;
                    };
                }
            }
            k += 1;
        }
        Some((best, next_visited))
    }
}

// ---------------------------------------------------------------------------
// 2. UiDrawList / VertexBatch / QuadVerts Capacity & Bounds (Verus-verified)
// ---------------------------------------------------------------------------

/// Clamp requested vertex count to `[0, span_floats / VERTEX_FLOATS]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        count <= 0 ==> r == 0,
        r * VERTEX_FLOATS <= span_floats,
        count > 0 ==> r <= count as usize,
        (count > 0 && (count as usize) <= span_floats / VERTEX_FLOATS) ==> r == count as usize,
))]
pub const fn clamp_vert_count(count: i32, span_floats: usize) -> usize {
    if count <= 0 {
        return 0;
    }
    let max_verts = span_floats / VERTEX_FLOATS;
    let req = count as usize;
    if req > max_verts { max_verts } else { req }
}

/// Doubling capacity growth `max(cur_cap * 2, needed)` with overflow checking.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(c) => c >= needed && c >= cur_cap,
            None => needed > usize::MAX / 2,
        }
))]
pub const fn grow_cap(cur_cap: usize, needed: usize) -> Option<usize> {
    if needed > usize::MAX / 2 {
        return None;
    }
    if cur_cap >= needed {
        return Some(cur_cap);
    }
    if cur_cap <= usize::MAX / 2 {
        let dbl = cur_cap * 2;
        if dbl >= needed {
            Some(dbl)
        } else {
            Some(needed)
        }
    } else {
        Some(needed)
    }
}

/// Exact float count for `quads` quads (`quads * 48`), rejecting overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(n) => n == quads * QUAD_FLOATS && n % VERTEX_FLOATS == 0 && n / VERTEX_FLOATS == quads * QUAD_VERTS,
            None => quads > usize::MAX / QUAD_FLOATS,
        }
))]
pub const fn quad_float_count(quads: usize) -> Option<usize> {
    if quads > usize::MAX / QUAD_FLOATS {
        None
    } else {
        Some(quads * QUAD_FLOATS)
    }
}

/// Exact vertex/index count for `quads` non-indexed quads (`quads * 6`), rejecting overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(n) => n == quads * QUAD_VERTS,
            None => quads > usize::MAX / QUAD_VERTS,
        }
))]
pub const fn quad_index_count(quads: usize) -> Option<usize> {
    if quads > usize::MAX / QUAD_VERTS {
        None
    } else {
        Some(quads * QUAD_VERTS)
    }
}

/// Convert float count into whole vertex count (`floats / 8`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r * VERTEX_FLOATS <= floats,
        floats - r * VERTEX_FLOATS < VERTEX_FLOATS,
))]
pub const fn vert_count_from_floats(floats: usize) -> usize {
    floats / VERTEX_FLOATS
}

/// Plan one `UiDrawList.Add` vertex append with overflow, resize, and full-dirty guarantees.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        vert_n <= MAX_DRAW_VERTS * VERTEX_FLOATS,
        verts_cap <= MAX_DRAW_VERTS * VERTEX_FLOATS * 2,
    ensures
        match r {
            Some(p) => {
                &&& p.clamped_verts > 0
                &&& p.clamped_verts * VERTEX_FLOATS <= span_floats
                &&& p.add_floats == p.clamped_verts * VERTEX_FLOATS
                &&& p.first_vert == vert_n / VERTEX_FLOATS
                &&& p.new_vert_n == vert_n + p.add_floats
                &&& p.new_vert_n <= p.new_cap
                &&& (p.need_resize != 0) <==> (p.new_vert_n > verts_cap)
                &&& (p.dirty_full != 0) <==> (p.new_vert_n > verts_cap || p.new_vert_n > prev_vert_n)
                &&& (vert_n % VERTEX_FLOATS == 0) ==> (p.first_vert * VERTEX_FLOATS == vert_n && p.new_vert_n % VERTEX_FLOATS == 0)
            }
            None => true,
        }
))]
pub fn draw_list_append_plan(
    vert_n: usize,
    verts_cap: usize,
    prev_vert_n: usize,
    span_floats: usize,
    req_verts: i32,
) -> Option<DrawAppendPlan> {
    let clamped = clamp_vert_count(req_verts, span_floats);
    if clamped == 0 || clamped > MAX_DRAW_VERTS {
        return None;
    }
    let add_floats = clamped * VERTEX_FLOATS;
    let max_total = MAX_DRAW_VERTS * VERTEX_FLOATS;
    if add_floats > max_total - vert_n {
        return None;
    }
    let new_vert_n = vert_n + add_floats;
    let need_resize = new_vert_n > verts_cap;
    let new_cap = if need_resize {
        match grow_cap(verts_cap, new_vert_n) {
            Some(c) => c,
            None => return None,
        }
    } else {
        verts_cap
    };
    let dirty_full = need_resize || new_vert_n > prev_vert_n;
    Some(DrawAppendPlan {
        clamped_verts: clamped,
        add_floats,
        first_vert: vert_n / VERTEX_FLOATS,
        new_vert_n,
        new_cap,
        need_resize: if need_resize { 1 } else { 0 },
        dirty_full: if dirty_full { 1 } else { 0 },
        _pad: [0; 6],
    })
}

/// Union a non-empty dirty float span `[lo, hi)` into `[dirty_start, dirty_end)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= lo <= hi,
    ensures
        lo == hi ==> (r.0 == dirty_start && r.1 == dirty_end),
        lo < hi ==> (r.0 <= lo && r.1 >= hi && r.0 < r.1),
        (lo < hi && dirty_start < dirty_end) ==> (r.0 <= dirty_start && r.1 >= dirty_end),
))]
pub const fn dirty_span_merge(dirty_start: i32, dirty_end: i32, lo: i32, hi: i32) -> (i32, i32) {
    if lo >= hi {
        return (dirty_start, dirty_end);
    }
    let ns = if lo < dirty_start { lo } else { dirty_start };
    let ne = if hi > dirty_end { hi } else { dirty_end };
    (ns, ne)
}

/// Exact first/last differing element range `[head, tail)` between two equal-length `u32` slices.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        src@.len() == dst@.len(),
    ensures
        r.0 <= r.1 <= src@.len(),
        forall|i: int| 0 <= i < (r.0 as int) ==> src@[i] == dst@[i],
        forall|i: int| (r.1 as int) <= i < src@.len() ==> src@[i] == dst@[i],
        r.0 < r.1 ==> (src@[r.0 as int] != dst@[r.0 as int] && src@[(r.1 - 1) as int] != dst@[(r.1 - 1) as int]),
        r.0 == r.1 ==> (forall|i: int| 0 <= i < src@.len() ==> src@[i] == dst@[i]),
))]
pub fn dirty_diff_u32(src: &[u32], dst: &[u32]) -> (usize, usize) {
    let n = src.len();
    let mut head: usize = 0;
    while head < n && src[head] == dst[head] {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                head <= n,
                n == src@.len(),
                src@.len() == dst@.len(),
                forall|i: int| 0 <= i < (head as int) ==> src@[i] == dst@[i],
            ]);
            verus_builtin::decreases(n - head);
        });
        head += 1;
    }
    if head == n {
        return (n, n);
    }
    let mut tail: usize = n;
    while tail > head && src[tail - 1] == dst[tail - 1] {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                head < tail <= n,
                n == src@.len(),
                src@.len() == dst@.len(),
                src@[head as int] != dst@[head as int],
                forall|i: int| 0 <= i < (head as int) ==> src@[i] == dst@[i],
                forall|i: int| (tail as int) <= i < (n as int) ==> src@[i] == dst@[i],
            ]);
            verus_builtin::decreases(tail - head);
        });
        tail -= 1;
    }
    (head, tail)
}

/// Whether two adjacent `UiCmd`s may merge into one draw call.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        a_kind == DRAW_KIND_ICON_PLT ==> !r,
        has_rows ==> !r,
        a_kind != b_kind ==> !r,
        r <==> (!has_rows && a_kind == b_kind && a_kind != DRAW_KIND_ICON_PLT && fields_equal),
))]
pub const fn cmd_can_merge(a_kind: u8, b_kind: u8, has_rows: bool, fields_equal: bool) -> bool {
    !has_rows && a_kind == b_kind && a_kind != DRAW_KIND_ICON_PLT && fields_equal
}

/// Verified vertex-batch flush bookkeeping: flushing deferred halo & body runs preserves
/// exact `VERTEX_FLOATS` alignment and total float count without overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        v_floats % VERTEX_FLOATS == 0,
        halo_floats % VERTEX_FLOATS == 0,
        body_floats % VERTEX_FLOATS == 0,
        v_floats <= MAX_DRAW_VERTS * VERTEX_FLOATS,
        halo_floats <= MAX_DRAW_VERTS * VERTEX_FLOATS,
        body_floats <= MAX_DRAW_VERTS * VERTEX_FLOATS,
    ensures
        r == v_floats + halo_floats + body_floats,
        r % VERTEX_FLOATS == 0,
        r / VERTEX_FLOATS == v_floats / VERTEX_FLOATS + halo_floats / VERTEX_FLOATS + body_floats / VERTEX_FLOATS,
))]
pub const fn batch_flush_floats(v_floats: usize, halo_floats: usize, body_floats: usize) -> usize {
    v_floats + halo_floats + body_floats
}

/// Exact vertex count emitted by `VertexBatch.Disc(segs)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        segs <= 16_384,
    ensures
        (segs < 3 || !radius_pos) ==> r == 0,
        (segs >= 3 && radius_pos) ==> r == (segs as usize) * TRI_VERTS,
))]
pub const fn disc_vert_count(segs: i32, radius_pos: bool) -> usize {
    if !radius_pos || segs < 3 {
        0
    } else {
        (segs as usize) * TRI_VERTS
    }
}

/// Exact vertex count emitted by `VertexBatch.Ring(segs)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        segs <= 16_384,
    ensures
        (segs < 3 || !outer_gt_inner || !outer_pos) ==> r == 0,
        (segs >= 3 && outer_pos && outer_gt_inner && !inner_pos) ==> r == (segs as usize) * TRI_VERTS,
        (segs >= 3 && outer_pos && outer_gt_inner && inner_pos) ==> r == (segs as usize) * QUAD_VERTS,
))]
pub const fn ring_vert_count(segs: i32, outer_pos: bool, outer_gt_inner: bool, inner_pos: bool) -> usize {
    if !outer_pos || !outer_gt_inner || segs < 3 {
        0
    } else if !inner_pos {
        (segs as usize) * TRI_VERTS
    } else {
        (segs as usize) * QUAD_VERTS
    }
}

/// Exact vertex count emitted by `VertexBatch.Wedge(segs)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        segs <= 16_384,
    ensures
        (segs < 1 || !radius_pos) ==> r == 0,
        (segs >= 1 && radius_pos) ==> r == (segs as usize) * TRI_VERTS,
))]
pub const fn wedge_vert_count(segs: i32, radius_pos: bool) -> usize {
    if !radius_pos || segs < 1 {
        0
    } else {
        (segs as usize) * TRI_VERTS
    }
}

// ---------------------------------------------------------------------------
// 3. Window Layering, WindowPlacement Clamping & Roundtrip (Verus-verified)
// ---------------------------------------------------------------------------

/// Effective `Window.Layer` given base layer and override gates.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        base_layer <= LAYER_POPUP,
    ensures
        (under_screen_fade || drop_under_gui) ==> r == LAYER_UNDER_GUI,
        (!under_screen_fade && !drop_under_gui && raise_above_nui) ==> r == LAYER_ABOVE_NUI,
        (!under_screen_fade && !drop_under_gui && !raise_above_nui) ==> r == base_layer,
        r <= LAYER_POPUP,
))]
pub const fn window_effective_layer(
    base_layer: u8,
    under_screen_fade: bool,
    drop_under_gui: bool,
    raise_above_nui: bool,
) -> u8 {
    if under_screen_fade || drop_under_gui {
        LAYER_UNDER_GUI
    } else if raise_above_nui {
        LAYER_ABOVE_NUI
    } else {
        base_layer
    }
}

/// Effective `Window.Band` given base layer, override gates, and popup state.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        base_layer <= LAYER_POPUP,
    ensures
        under_screen_fade ==> r == LAYER_UNDER_GUI,
        (!under_screen_fade && popup_open) ==> r == LAYER_POPUP,
        (!under_screen_fade && !popup_open) ==> r == spec_window_layer(base_layer, false, drop_under_gui, raise_above_nui),
        r <= LAYER_POPUP,
))]
pub const fn window_effective_band(
    base_layer: u8,
    under_screen_fade: bool,
    drop_under_gui: bool,
    raise_above_nui: bool,
    popup_open: bool,
) -> u8 {
    if under_screen_fade {
        LAYER_UNDER_GUI
    } else if popup_open {
        LAYER_POPUP
    } else {
        window_effective_layer(base_layer, false, drop_under_gui, raise_above_nui)
    }
}

/// Clamp one window axis so `[r, r + size]` stays inside `[0, viewport]`, pinning to `0`
/// whenever `size > viewport`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= size <= PLACEMENT_RECT_MAX,
        0 <= viewport <= PLACEMENT_RECT_MAX,
    ensures
        0 <= r,
        size <= viewport ==> r + size <= viewport,
        size > viewport ==> r == 0,
        (0 <= pos && pos + size <= viewport) ==> r == pos,
))]
pub const fn clamp_axis_i32(pos: i32, size: i32, viewport: i32) -> i32 {
    let max_pos = if viewport > size { viewport - size } else { 0 };
    if pos < 0 {
        0
    } else if pos > max_pos {
        max_pos
    } else {
        pos
    }
}

/// Clamp saved window dimensions into `[min(min_axis, max_axis), max_axis]` where
/// `max_axis = max(80, vp - margin)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= vw <= PLACEMENT_RECT_MAX,
        0 <= vh <= PLACEMENT_RECT_MAX,
        0 <= min_w <= PLACEMENT_RECT_MAX,
        0 <= min_h <= PLACEMENT_RECT_MAX,
        0 <= margin <= PLACEMENT_RECT_MAX,
    ensures
        0 <= r.0 <= PLACEMENT_RECT_MAX,
        0 <= r.1 <= PLACEMENT_RECT_MAX,
        r.0 <= (if vw - margin > PLACEMENT_MIN_MAX_AXIS { vw - margin } else { PLACEMENT_MIN_MAX_AXIS as int }),
        r.1 <= (if vh - margin > PLACEMENT_MIN_MAX_AXIS { vh - margin } else { PLACEMENT_MIN_MAX_AXIS as int }),
        (vw - margin >= min_w && vw - margin >= PLACEMENT_MIN_MAX_AXIS) ==> r.0 >= min_w,
        (vh - margin >= min_h && vh - margin >= PLACEMENT_MIN_MAX_AXIS) ==> r.1 >= min_h,
))]
pub const fn resolve_size_i32(
    vw: i32,
    vh: i32,
    min_w: i32,
    min_h: i32,
    margin: i32,
    stored_w: i32,
    stored_h: i32,
) -> (i32, i32) {
    let max_w = if vw - margin > PLACEMENT_MIN_MAX_AXIS {
        vw - margin
    } else {
        PLACEMENT_MIN_MAX_AXIS
    };
    let max_h = if vh - margin > PLACEMENT_MIN_MAX_AXIS {
        vh - margin
    } else {
        PLACEMENT_MIN_MAX_AXIS
    };
    let lo_w = if min_w < max_w { min_w } else { max_w };
    let lo_h = if min_h < max_h { min_h } else { max_h };
    let w = if stored_w < lo_w {
        lo_w
    } else if stored_w > max_w {
        max_w
    } else {
        stored_w
    };
    let h = if stored_h < lo_h {
        lo_h
    } else if stored_h > max_h {
        max_h
    } else {
        stored_h
    };
    (w, h)
}

/// Resolve full clamped window rect `(x, y, w, h)` fitting inside `vw x vh`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= vw <= PLACEMENT_RECT_MAX,
        0 <= vh <= PLACEMENT_RECT_MAX,
        0 <= min_w <= PLACEMENT_RECT_MAX,
        0 <= min_h <= PLACEMENT_RECT_MAX,
        0 <= margin <= PLACEMENT_RECT_MAX,
    ensures
        0 <= r.0 && 0 <= r.1 && 0 <= r.2 && 0 <= r.3,
        r.2 <= vw ==> r.0 + r.2 <= vw,
        r.3 <= vh ==> r.1 + r.3 <= vh,
        r.2 > vw ==> r.0 == 0,
        r.3 > vh ==> r.1 == 0,
))]
#[allow(clippy::too_many_arguments)]
pub const fn resolve_rect_i32(
    vw: i32,
    vh: i32,
    min_w: i32,
    min_h: i32,
    margin: i32,
    placed: bool,
    stored_x: i32,
    stored_y: i32,
    stored_w: i32,
    stored_h: i32,
    default_x: i32,
    default_y: i32,
) -> (i32, i32, i32, i32) {
    let (w, h) = resolve_size_i32(vw, vh, min_w, min_h, margin, stored_w, stored_h);
    let rx = if placed { stored_x } else { default_x };
    let ry = if placed { stored_y } else { default_y };
    let x = clamp_axis_i32(rx, w, vw);
    let y = clamp_axis_i32(ry, h, vh);
    (x, y, w, h)
}

/// Serialize a well-formed `PlacementRecord` into a fixed 12-byte little-endian wire buffer
/// with magic prefix `"PL"` and version `1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(buf =>
    requires
        spec_placement_wf(rec),
    ensures
        buf[0] == b'P' && buf[1] == b'L' && buf[2] == 1u8,
        buf[3] == ((rec.placed & 1u8) | ((rec.has_w & 1u8) << 1) | ((rec.has_h & 1u8) << 2)),
        buf[4] == (rec.x & 0xFFu16) as u8 && buf[5] == (rec.x >> 8) as u8,
        buf[6] == (rec.y & 0xFFu16) as u8 && buf[7] == (rec.y >> 8) as u8,
        buf[8] == (rec.w & 0xFFu16) as u8 && buf[9] == (rec.w >> 8) as u8,
        buf[10] == (rec.h & 0xFFu16) as u8 && buf[11] == (rec.h >> 8) as u8,
))]
pub const fn encode_placement_record(rec: PlacementRecord) -> [u8; PLACEMENT_WIRE_LEN] {
    let flags = (rec.placed & 1) | ((rec.has_w & 1) << 1) | ((rec.has_h & 1) << 2);
    [
        b'P',
        b'L',
        1,
        flags,
        (rec.x & 0xFF) as u8,
        (rec.x >> 8) as u8,
        (rec.y & 0xFF) as u8,
        (rec.y >> 8) as u8,
        (rec.w & 0xFF) as u8,
        (rec.w >> 8) as u8,
        (rec.h & 0xFF) as u8,
        (rec.h >> 8) as u8,
    ]
}

/// Parse a 12-byte wire buffer back into a validated `PlacementRecord`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> spec_placement_wf(r.unwrap()),
        buf.len() < PLACEMENT_WIRE_LEN ==> r.is_none(),
        (buf.len() >= PLACEMENT_WIRE_LEN && (buf[0] != b'P' || buf[1] != b'L' || buf[2] != 1u8)) ==> r.is_none(),
        (buf.len() >= PLACEMENT_WIRE_LEN && (buf[3] & 0xF8u8) != 0) ==> r.is_none(),
        (buf.len() >= PLACEMENT_WIRE_LEN
            && buf[0] == b'P' && buf[1] == b'L' && buf[2] == 1u8
            && (buf[3] & 0xF8u8) == 0
            && (((buf[4] as u16) | ((buf[5] as u16) << 8)) <= PLACEMENT_RECT_MAX as u16)
            && (((buf[6] as u16) | ((buf[7] as u16) << 8)) <= PLACEMENT_RECT_MAX as u16)
            && (((buf[8] as u16) | ((buf[9] as u16) << 8)) <= PLACEMENT_RECT_MAX as u16)
            && (((buf[10] as u16) | ((buf[11] as u16) << 8)) <= PLACEMENT_RECT_MAX as u16))
            ==> r == Some(PlacementRecord {
                x: (buf[4] as u16) | ((buf[5] as u16) << 8),
                y: (buf[6] as u16) | ((buf[7] as u16) << 8),
                w: (buf[8] as u16) | ((buf[9] as u16) << 8),
                h: (buf[10] as u16) | ((buf[11] as u16) << 8),
                placed: buf[3] & 1u8,
                has_w: (buf[3] >> 1) & 1u8,
                has_h: (buf[3] >> 2) & 1u8,
                _pad: 0u8,
            }),
))]
pub fn decode_placement_record(buf: &[u8]) -> Option<PlacementRecord> {
    if buf.len() < PLACEMENT_WIRE_LEN {
        return None;
    }
    if buf[0] != b'P' || buf[1] != b'L' || buf[2] != 1 {
        return None;
    }
    let flags = buf[3];
    if (flags & 0xF8) != 0 {
        return None;
    }
    let x = (buf[4] as u16) | ((buf[5] as u16) << 8);
    let y = (buf[6] as u16) | ((buf[7] as u16) << 8);
    let w = (buf[8] as u16) | ((buf[9] as u16) << 8);
    let h = (buf[10] as u16) | ((buf[11] as u16) << 8);
    if x > PLACEMENT_RECT_MAX as u16
        || y > PLACEMENT_RECT_MAX as u16
        || w > PLACEMENT_RECT_MAX as u16
        || h > PLACEMENT_RECT_MAX as u16
    {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((flags & 1u8) <= 1u8 && ((flags >> 1) & 1u8) <= 1u8 && ((flags >> 2) & 1u8) <= 1u8) by (bit_vector);
    }
    Some(PlacementRecord {
        x,
        y,
        w,
        h,
        placed: flags & 1,
        has_w: (flags >> 1) & 1,
        has_h: (flags >> 2) & 1,
        _pad: 0,
    })
}

/// Verified lossless serialization/parse roundtrip for every valid `PlacementRecord`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_placement_wf(rec),
    ensures
        r == Some(rec),
))]
pub fn placement_roundtrip(rec: PlacementRecord) -> Option<PlacementRecord> {
    let buf = encode_placement_record(rec);
    let dec = decode_placement_record(&buf);
    #[cfg(verus_keep_ghost)]
    proof! {
        let flags: u8 = buf[3];
        let p: u8 = rec.placed;
        let hw: u8 = rec.has_w;
        let hh: u8 = rec.has_h;
        assert((flags & 0xF8u8) == 0 && (flags & 1u8) == p
            && ((flags >> 1) & 1u8) == hw && ((flags >> 2) & 1u8) == hh) by (bit_vector)
            requires
                p <= 1u8,
                hw <= 1u8,
                hh <= 1u8,
                flags == ((p & 1u8) | ((hw & 1u8) << 1) | ((hh & 1u8) << 2));
        let rx: u16 = rec.x;
        let b4: u8 = buf[4];
        let b5: u8 = buf[5];
        assert(((b4 as u16) | ((b5 as u16) << 8)) == rx) by (bit_vector)
            requires b4 == (rx & 0xFFu16) as u8, b5 == (rx >> 8) as u8;
        let ry: u16 = rec.y;
        let b6: u8 = buf[6];
        let b7: u8 = buf[7];
        assert(((b6 as u16) | ((b7 as u16) << 8)) == ry) by (bit_vector)
            requires b6 == (ry & 0xFFu16) as u8, b7 == (ry >> 8) as u8;
        let rw: u16 = rec.w;
        let b8: u8 = buf[8];
        let b9: u8 = buf[9];
        assert(((b8 as u16) | ((b9 as u16) << 8)) == rw) by (bit_vector)
            requires b8 == (rw & 0xFFu16) as u8, b9 == (rw >> 8) as u8;
        let rh: u16 = rec.h;
        let b10: u8 = buf[10];
        let b11: u8 = buf[11];
        assert(((b10 as u16) | ((b11 as u16) << 8)) == rh) by (bit_vector)
            requires b10 == (rh & 0xFFu16) as u8, b11 == (rh >> 8) as u8;
    }
    dec
}

// ---------------------------------------------------------------------------
// 4. GuiFrame / NkFrame / LoadScreen / MenuGear / GearAttention / ThemeTransition
// ---------------------------------------------------------------------------

/// Produce the exact bottom-to-top 2D draw step plan for `GuiFrame.Draw`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        windows ==> (
            r.1 == 7
            && r.0[0] == GUI_STEP_UNDER_GUI
            && r.0[1] == GUI_STEP_PANELS
            && r.0[2] == GUI_STEP_BELOW_NUI
            && r.0[3] == GUI_STEP_NUI
            && r.0[4] == GUI_STEP_ABOVE_NUI
            && r.0[5] == GUI_STEP_POPUP
            && r.0[6] == GUI_STEP_OVERLAYS
        ),
        !windows ==> (
            r.1 == 3
            && r.0[0] == GUI_STEP_PANELS
            && r.0[1] == GUI_STEP_NUI
            && r.0[2] == GUI_STEP_OVERLAYS
        ),
))]
pub const fn gui_frame_plan(windows: bool) -> ([u8; 7], usize) {
    if windows {
        (
            [
                GUI_STEP_UNDER_GUI,
                GUI_STEP_PANELS,
                GUI_STEP_BELOW_NUI,
                GUI_STEP_NUI,
                GUI_STEP_ABOVE_NUI,
                GUI_STEP_POPUP,
                GUI_STEP_OVERLAYS,
            ],
            7,
        )
    } else {
        (
            [
                GUI_STEP_PANELS,
                GUI_STEP_NUI,
                GUI_STEP_OVERLAYS,
                0,
                0,
                0,
                0,
            ],
            3,
        )
    }
}

/// `NkFrame.World`: returns `(should_draw_under_gui, next_under_drawn)`.
/// Guarantees a second world view in the same frame never draws `UnderGui` twice.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 == !under_drawn,
        r.1 == true,
))]
pub const fn nk_frame_world_step(under_drawn: bool) -> (bool, bool) {
    if under_drawn {
        (false, true)
    } else {
        (true, true)
    }
}

/// `NkFrame.Flush` starting layer: `BelowNui` when world already drew `UnderGui`, else `UnderGui`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        world_drawn ==> r == LAYER_BELOW_NUI,
        !world_drawn ==> r == LAYER_UNDER_GUI,
))]
pub const fn nk_frame_flush_from_layer(world_drawn: bool) -> u8 {
    if world_drawn {
        LAYER_BELOW_NUI
    } else {
        LAYER_UNDER_GUI
    }
}

/// Clamp load-screen progress in basis points (`0..=10_000`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r <= BPS_ONE,
        bps <= 0 ==> r == 0,
        bps >= BPS_ONE ==> r == BPS_ONE,
        (0 <= bps <= BPS_ONE) ==> r == bps,
))]
pub const fn load_screen_clamp_bps(bps: i32) -> i32 {
    if bps <= 0 {
        0
    } else if bps >= BPS_ONE {
        BPS_ONE
    } else {
        bps
    }
}

/// Monotonic load-screen progress advance in basis points: never steps backwards and stays <= 100%.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= shown_bps <= BPS_ONE,
    ensures
        shown_bps <= r <= BPS_ONE,
))]
pub const fn load_screen_advance_bps(shown_bps: i32, target_bps: i32) -> i32 {
    let clamped = load_screen_clamp_bps(target_bps);
    if clamped > shown_bps { clamped } else { shown_bps }
}

/// Whether the settings gear surface is active (main menu or in-game Options panel).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (at_main_menu || options_open),
))]
pub const fn gear_surface_active(at_main_menu: bool, options_open: bool) -> bool {
    at_main_menu || options_open
}

/// Whether the bottom-left settings gear is visible in the viewport.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((at_main_menu || options_open) && w_pos && h_pos),
))]
pub const fn gear_visible(at_main_menu: bool, options_open: bool, w_pos: bool, h_pos: bool) -> bool {
    gear_surface_active(at_main_menu, options_open) && w_pos && h_pos
}

/// Routing decision for `UiHostService.OnGearButton`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!surface || !contains) ==> r == GEAR_ACT_PASS_THROUGH,
        (surface && contains && down && button == 1) ==> r == GEAR_ACT_OPEN_PANEL,
        (surface && contains && !down && button == 1 && options_open && panel_open) ==> r == GEAR_ACT_RESUME_OPTIONS,
        (surface && contains && !(down && button == 1) && !(!down && button == 1 && options_open && panel_open)) ==> r == GEAR_ACT_SWALLOW,
))]
pub const fn gear_button_action(
    surface: bool,
    contains: bool,
    down: bool,
    button: i32,
    options_open: bool,
    panel_open: bool,
) -> u8 {
    if !surface || !contains {
        return GEAR_ACT_PASS_THROUGH;
    }
    if down && button == 1 {
        GEAR_ACT_OPEN_PANEL
    } else if !down && button == 1 && options_open && panel_open {
        GEAR_ACT_RESUME_OPTIONS
    } else {
        GEAR_ACT_SWALLOW
    }
}

/// Icon face pixel size for a GUI scale in basis points (`10_000 = 1.0x`), floored at 100px.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        scale_bps <= 100_000,
    ensures
        r >= 100,
        scale_bps <= BPS_ONE ==> r == 100,
))]
pub const fn gear_face_for_scale_bps(scale_bps: i32) -> i32 {
    let clamped = if scale_bps < BPS_ONE { BPS_ONE } else { scale_bps };
    (clamped + 50) / 100
}

/// Clamp `MenuGear.Tick` frame delta (microseconds) to `[0, GEAR_MAX_DT_US]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r <= GEAR_MAX_DT_US,
))]
pub const fn gear_tick_dt_clamp_us(dt_us: i64) -> i64 {
    if dt_us <= 0 {
        0
    } else if dt_us > GEAR_MAX_DT_US {
        GEAR_MAX_DT_US
    } else {
        dt_us
    }
}

/// Wrap one step of gear angle (milliradians) into `[0, TAU_MRAD)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= angle_mrad < TAU_MRAD,
        0 <= delta_mrad <= TAU_MRAD,
    ensures
        0 <= r < TAU_MRAD,
))]
pub const fn gear_advance_angle_mrad(angle_mrad: i32, delta_mrad: i32) -> i32 {
    let next = angle_mrad + delta_mrad;
    if next >= TAU_MRAD {
        next - TAU_MRAD
    } else {
        next
    }
}

// ---- GearAttentionQueue (Verus-verified ordered distinct owner queue) ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_attn_wf(&r),
        r.len == 0,
))]
pub const fn attention_queue_new() -> GearAttentionQueue {
    GearAttentionQueue {
        owners: [0u64; MAX_ATTENTION_REASONS],
        len: 0,
    }
}

impl Default for GearAttentionQueue {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        attention_queue_new()
    }
}

impl GearAttentionQueue {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        attention_queue_new()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            spec_attn_wf(self),
        ensures
            match r {
                Some(idx) => idx < self.len && spec_attn_slot(self.owners@, idx as int) == owner,
                None => !spec_attn_contains(self, owner),
            }
    ))]
    pub fn find_owner(&self, owner: u64) -> Option<usize> {
        let mut i: usize = 0;
        while i < self.len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.len,
                    spec_attn_wf(self),
                    forall|k: int| 0 <= k < (i as int) ==> #[trigger] spec_attn_slot(self.owners@, k) != owner,
                ]);
                verus_builtin::decreases(self.len - i);
            });
            if self.owners[i] == owner {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Stand `owner` in place if already present, else append at the tail.
    /// Returns `Some((index, is_new))` on success, or `None` if `owner == 0` or full.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            spec_attn_wf(old(self)),
        ensures
            spec_attn_wf(final(self)),
            owner == 0 ==> (r.is_none() && final(self).len == old(self).len && final(self).owners@ == old(self).owners@),
            (owner != 0 && spec_attn_contains(old(self), owner)) ==> (
                r.is_some()
                && !r.unwrap().1
                && r.unwrap().0 < final(self).len
                && final(self).len == old(self).len
                && final(self).owners@ == old(self).owners@
                && spec_attn_slot(final(self).owners@, r.unwrap().0 as int) == owner
            ),
            (owner != 0 && !spec_attn_contains(old(self), owner) && old(self).len < MAX_ATTENTION_REASONS) ==> (
                r == Some((old(self).len, true))
                && final(self).len == old(self).len + 1
                && spec_attn_slot(final(self).owners@, old(self).len as int) == owner
                && (forall|k: int| 0 <= k < (old(self).len as int)
                    ==> #[trigger] spec_attn_slot(final(self).owners@, k) == spec_attn_slot(old(self).owners@, k))
            ),
            (owner != 0 && !spec_attn_contains(old(self), owner) && old(self).len == MAX_ATTENTION_REASONS) ==> (
                r.is_none() && final(self).len == old(self).len && final(self).owners@ == old(self).owners@
            ),
    ))]
    pub fn raise(&mut self, owner: u64) -> Option<(usize, bool)> {
        if owner == 0 {
            return None;
        }
        if let Some(idx) = self.find_owner(owner) {
            return Some((idx, false));
        }
        if self.len >= MAX_ATTENTION_REASONS {
            return None;
        }
        let idx = self.len;
        self.owners[idx] = owner;
        self.len = idx + 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|k: int| 0 <= k < (self.len as int)
                implies spec_attn_slot(self.owners@, k) != 0 by {
                if k < (idx as int) {
                    assert(spec_attn_slot(self.owners@, k) == spec_attn_slot(old(self).owners@, k));
                }
            };
            assert forall|i: int, j: int| 0 <= i < j < (self.len as int)
                implies spec_attn_slot(self.owners@, i) != spec_attn_slot(self.owners@, j) by {
                if j == (idx as int) {
                    assert(spec_attn_slot(old(self).owners@, i) != owner);
                } else {
                    assert(spec_attn_slot(self.owners@, i) == spec_attn_slot(old(self).owners@, i));
                    assert(spec_attn_slot(self.owners@, j) == spec_attn_slot(old(self).owners@, j));
                }
            };
        }
        Some((idx, true))
    }

    /// Remove `owner` while preserving the exact relative order of all remaining owners.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            spec_attn_wf(old(self)),
        ensures
            spec_attn_wf(final(self)),
            !spec_attn_contains(final(self), owner),
            r == spec_attn_contains(old(self), owner),
            r ==> final(self).len + 1 == old(self).len,
            !r ==> (final(self).len == old(self).len && final(self).owners@ == old(self).owners@),
    ))]
    pub fn clear(&mut self, owner: u64) -> bool {
        let Some(idx) = self.find_owner(owner) else {
            return false;
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(spec_attn_slot(old(self).owners@, idx as int) == owner);
        }
        let old_len = self.len;
        let mut i = idx;
        while i + 1 < old_len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    idx <= i < old_len,
                    old_len == old(self).len,
                    old_len <= MAX_ATTENTION_REASONS,
                    self.len == old_len,
                    spec_attn_wf(old(self)),
                    old(self).owners@[idx as int] == owner,
                    forall|k: int| 0 <= k < (idx as int)
                        ==> self.owners@[k] == old(self).owners@[k],
                    forall|k: int| (idx as int) <= k < (i as int)
                        ==> self.owners@[k] == old(self).owners@[k + 1],
                    forall|k: int| (i as int) < k < (old_len as int)
                        ==> self.owners@[k] == old(self).owners@[k],
                ]);
                verus_builtin::decreases(old_len - i);
            });
            let next_val = self.owners[i + 1];
            self.owners[i] = next_val;
            i += 1;
        }
        self.owners[old_len - 1] = 0;
        self.len = old_len - 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|k: int| 0 <= k < (self.len as int)
                implies spec_attn_slot(self.owners@, k) != 0 by {
                if k < (idx as int) {
                    assert(spec_attn_slot(self.owners@, k) == spec_attn_slot(old(self).owners@, k));
                } else {
                    assert(spec_attn_slot(self.owners@, k) == spec_attn_slot(old(self).owners@, k + 1));
                }
            };
            assert forall|a: int, b: int| 0 <= a < b < (self.len as int)
                implies spec_attn_slot(self.owners@, a) != spec_attn_slot(self.owners@, b) by {
                let oa = if a < (idx as int) { a } else { a + 1 };
                let ob = if b < (idx as int) { b } else { b + 1 };
                assert(0 <= oa < ob < (old_len as int));
                assert(spec_attn_slot(self.owners@, a) == spec_attn_slot(old(self).owners@, oa));
                assert(spec_attn_slot(self.owners@, b) == spec_attn_slot(old(self).owners@, ob));
            };
            assert(!spec_attn_contains(self, owner)) by {
                if spec_attn_contains(self, owner) {
                    let k = choose|k: int| 0 <= k < (self.len as int) && spec_attn_slot(self.owners@, k) == owner;
                    let ok = if k < (idx as int) { k } else { k + 1 };
                    assert(ok != (idx as int));
                    assert(spec_attn_slot(old(self).owners@, ok) == spec_attn_slot(old(self).owners@, idx as int));
                }
            };
        }
        true
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            spec_attn_wf(self),
        ensures
            self.len == 0 ==> r == 0,
            self.len > 0 ==> (r == spec_attn_slot(self.owners@, 0) && r != 0),
    ))]
    pub const fn head_owner(&self) -> u64 {
        if self.len > 0 { self.owners[0] } else { 0 }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            !at_main_menu ==> !r,
            r == (at_main_menu && self.len > 0),
    ))]
    pub const fn badge_shown(&self, at_main_menu: bool) -> bool {
        at_main_menu && self.len > 0
    }
}

// ---- ThemeTransition State Machine & Progress/Radius Clamping (Verus-verified) ----

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        depth < u32::MAX ==> r == depth + 1,
        r >= depth,
))]
pub const fn theme_begin_suppress(depth: u32) -> u32 {
    if depth < u32::MAX { depth + 1 } else { u32::MAX }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        depth > 0 ==> r == depth - 1,
        depth == 0 ==> r == 0,
))]
pub const fn theme_end_suppress(depth: u32) -> u32 {
    if depth > 0 { depth - 1 } else { 0 }
}

/// `ThemeTransition.ShouldDefer`: returns `(should_defer, next_server_held)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.1 == server_held,
        r.0 == (visual_changed && !(server_held || prev_server_held) && live && suppress_depth == 0 && knob_on),
))]
pub const fn theme_should_defer(
    live: bool,
    suppress_depth: u32,
    prev_server_held: bool,
    server_held: bool,
    visual_changed: bool,
    knob_on: bool,
) -> (bool, bool) {
    let policy = server_held || prev_server_held;
    let defer = visual_changed && !policy && live && suppress_depth == 0 && knob_on;
    (defer, server_held)
}

/// `ThemeTransition.CompleteCapture`: returns `(should_commit, next_pending, next_revealing)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !pending ==> (!r.0 && !r.1 && r.2 == revealing),
        pending ==> (r.0 && !r.1 && r.2 == (w > 0 && h > 0)),
))]
pub const fn theme_complete_capture_step(
    pending: bool,
    revealing: bool,
    w: i32,
    h: i32,
) -> (bool, bool, bool) {
    if !pending {
        return (false, false, revealing);
    }
    (true, false, w > 0 && h > 0)
}

/// `ThemeTransition.Cancel`: returns `(should_commit, next_pending, next_revealing)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 == pending,
        !r.1 && !r.2,
))]
pub const fn theme_cancel_step(pending: bool) -> (bool, bool, bool) {
    (pending, false, false)
}

/// Whether an active reveal sample is valid (matching viewport & within duration).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (revealing && w > 0 && h > 0 && w == snap_w && h == snap_h && elapsed_us < THEME_DURATION_US),
))]
pub const fn theme_sample_valid(
    revealing: bool,
    w: i32,
    h: i32,
    snap_w: i32,
    snap_h: i32,
    elapsed_us: i64,
) -> bool {
    revealing && w > 0 && h > 0 && w == snap_w && h == snap_h && elapsed_us < THEME_DURATION_US
}

/// Progress of a reveal sweep in basis points (`0..=10_000`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r <= BPS_ONE,
        elapsed_us <= 0 ==> r == 0,
        elapsed_us >= THEME_DURATION_US ==> r == BPS_ONE,
))]
pub fn theme_progress_bps(elapsed_us: i64) -> i32 {
    if elapsed_us <= 0 {
        return 0;
    }
    if elapsed_us >= THEME_DURATION_US {
        return BPS_ONE;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 < (elapsed_us as int) * (BPS_ONE as int) < (THEME_DURATION_US as int) * (BPS_ONE as int)) by (nonlinear_arith)
            requires 0 < elapsed_us < THEME_DURATION_US;
    }
    let num: i64 = elapsed_us * (BPS_ONE as i64);
    let q: i64 = num / THEME_DURATION_US;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= q <= BPS_ONE as i64) by (nonlinear_arith)
            requires 0 < elapsed_us < THEME_DURATION_US,
                num == elapsed_us * (BPS_ONE as i64),
                q == num / THEME_DURATION_US;
    }
    q as i32
}

/// Feather width in pixels, clamped to `[24, 64]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= w <= PLACEMENT_RECT_MAX,
        0 <= h <= PLACEMENT_RECT_MAX,
    ensures
        THEME_MIN_FEATHER_PX <= r <= THEME_MAX_FEATHER_PX,
))]
pub const fn theme_feather_px_i32(w: i32, h: i32) -> i32 {
    let m = if w < h { w } else { h };
    let raw = (m * 45) / 1000;
    if raw < THEME_MIN_FEATHER_PX {
        THEME_MIN_FEATHER_PX
    } else if raw > THEME_MAX_FEATHER_PX {
        THEME_MAX_FEATHER_PX
    } else {
        raw
    }
}

/// Sweeping reveal radius clamped to `[-feather, max_r + feather]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        THEME_MIN_FEATHER_PX <= feather <= THEME_MAX_FEATHER_PX,
        0 <= max_r <= 32_768,
        0 <= ease_bps <= BPS_ONE,
    ensures
        -feather <= r <= max_r + feather,
        ease_bps == 0 ==> r == -feather,
        ease_bps == BPS_ONE ==> r == max_r + feather,
))]
pub fn theme_radius_i32(feather: i32, max_r: i32, ease_bps: i32) -> i32 {
    let span: i64 = (max_r as i64) + 2i64 * (feather as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (ease_bps as int) * (span as int) <= (BPS_ONE as int) * 33_000) by (nonlinear_arith)
            requires 0 <= ease_bps <= BPS_ONE, 0 <= span <= 33_000;
    }
    let num: i64 = (ease_bps as i64) * span;
    let delta: i64 = num / (BPS_ONE as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= delta <= span) by (nonlinear_arith)
            requires 0 <= ease_bps <= BPS_ONE, 0 <= span <= 33_000,
                num == (ease_bps as i64) * span,
                delta == num / (BPS_ONE as i64);
        assert(ease_bps == BPS_ONE ==> delta == span) by (nonlinear_arith)
            requires 0 <= span <= 33_000,
                num == (ease_bps as i64) * span,
                delta == num / (BPS_ONE as i64);
        assert(ease_bps == 0 ==> delta == 0) by (nonlinear_arith)
            requires 0 <= span <= 33_000,
                num == (ease_bps as i64) * span,
                delta == num / (BPS_ONE as i64);
    }
    -(feather) + (delta as i32)
}

// ---------------------------------------------------------------------------
// 5. EngineTtfGuard Parameter Validation Bounds (Verus-verified)
// ---------------------------------------------------------------------------

/// Validate `CAuroraTTFTexture::Load(height, count)` parameters using IEEE 754 `f32` bits:
/// `height` must be finite in `(0.0, 1024.0]` and `count` in `[0, 65536]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (spec_f32_bits_positive_finite_le_1024(height_bits) && 0 <= count <= MAX_ENGINE_CODEPOINTS),
        height_bits == 0u32 ==> !r,
        height_bits > MAX_ENGINE_FONT_PX_BITS ==> !r,
        (count < 0 || count > MAX_ENGINE_CODEPOINTS) ==> !r,
))]
pub const fn ttf_bake_params_valid_bits(height_bits: u32, count: i32) -> bool {
    height_bits > 0
        && height_bits <= MAX_ENGINE_FONT_PX_BITS
        && count >= 0
        && count <= MAX_ENGINE_CODEPOINTS
}

/// Validate `CRes` buffer pointer and byte size before passing to `cx_core::var_font`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (data_non_null && MIN_TTF_RES_BYTES <= size <= MAX_TTF_RES_BYTES),
        !data_non_null ==> !r,
        size < MIN_TTF_RES_BYTES ==> !r,
        size > MAX_TTF_RES_BYTES ==> !r,
))]
pub const fn ttf_resource_size_valid(data_non_null: bool, size: i32) -> bool {
    data_non_null && size >= MIN_TTF_RES_BYTES && size <= MAX_TTF_RES_BYTES
}

/// Final guard decision for `CAuroraTTFTexture::Load`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !params_ok ==> r == TTF_ACT_REFUSE,
        (params_ok && can_validate && has_res && !sfnt_ok) ==> r == TTF_ACT_REFUSE,
        (params_ok && can_validate && has_res && sfnt_ok) ==> r == TTF_ACT_ALLOW_VALIDATED,
        (params_ok && (!can_validate || !has_res)) ==> r == TTF_ACT_ALLOW_UNVALIDATED,
))]
pub const fn ttf_guard_decision(
    params_ok: bool,
    can_validate: bool,
    has_res: bool,
    sfnt_ok: bool,
) -> u8 {
    if !params_ok {
        return TTF_ACT_REFUSE;
    }
    if can_validate && has_res {
        if sfnt_ok {
            TTF_ACT_ALLOW_VALIDATED
        } else {
            TTF_ACT_REFUSE
        }
    } else {
        TTF_ACT_ALLOW_UNVALIDATED
    }
}

// ---------------------------------------------------------------------------
// 6. UiHostService Resize Schedule & GameGate (Verus-verified)
// ---------------------------------------------------------------------------

/// `UiHostService.ResizeTick` schedule decision.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 < freq <= 10_000_000_000i64,
        0 <= resize_at <= 3600,
    ensures
        (resize_at == 0 || !has_window || step > 1) ==> r == RESIZE_ACT_NONE,
        (resize_at > 0 && has_window && step <= 1 && !armed) ==> r == RESIZE_ACT_ARM,
        (resize_at > 0 && has_window && armed && step == 0 && elapsed_ticks >= (resize_at as i64) * freq) ==> r == RESIZE_ACT_HALVE,
        (resize_at > 0 && has_window && armed && step == 1 && elapsed_ticks >= (resize_at as i64) * 2 * freq) ==> r == RESIZE_ACT_RESTORE,
))]
pub fn resize_schedule_step(
    resize_at: i32,
    step: u8,
    has_window: bool,
    armed: bool,
    elapsed_ticks: i64,
    freq: i64,
) -> u8 {
    if resize_at <= 0 || !has_window || step > 1 {
        return RESIZE_ACT_NONE;
    }
    if !armed {
        return RESIZE_ACT_ARM;
    }
    let mult: i64 = (step as i64) + 1;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 < (resize_at as int) * (mult as int) <= 7200) by (nonlinear_arith)
            requires 0 < resize_at <= 3600, 1 <= mult <= 2;
    }
    let sec: i64 = (resize_at as i64) * mult;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 < (sec as int) * (freq as int) <= 72_000_000_000_000int) by (nonlinear_arith)
            requires 0 < sec <= 7200, 0 < freq <= 10_000_000_000i64;
    }
    let due: i64 = sec * freq;
    if elapsed_ticks < due {
        return RESIZE_ACT_NONE;
    }
    if step == 0 {
        RESIZE_ACT_HALVE
    } else {
        RESIZE_ACT_RESTORE
    }
}

/// Compute `(target_width, new_saved_width)` for `ResizeTick` halve/restore steps.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cur_w >= 0,
        saved_w >= 0,
    ensures
        half ==> (r.0 == cur_w / 2 && r.1 == cur_w),
        (!half && saved_w > 0) ==> (r.0 == saved_w && r.1 == saved_w),
        (!half && saved_w == 0) ==> (r.0 == cur_w && r.1 == 0),
))]
pub const fn resize_target_width(half: bool, cur_w: i32, saved_w: i32) -> (i32, i32) {
    if half {
        (cur_w / 2, cur_w)
    } else if saved_w > 0 {
        (saved_w, saved_w)
    } else {
        (cur_w, saved_w)
    }
}

/// Compute all six `GameGate` booleans from raw engine pointers/flags.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.in_module == has_win,
        r.in_world == (has_win && !opt),
        r.in_game == (has_win && !opt && !hud),
        r.at_main_menu == (!has_win && has_main_menu),
        r.options_open == (has_win && options_shown),
        r.screen_fade == (has_win && fade_shown),
        r.in_game ==> r.in_world,
        r.in_world ==> r.in_module,
        r.at_main_menu ==> !r.in_module,
        r.options_open ==> r.in_module,
        r.screen_fade ==> r.in_module,
))]
pub const fn game_gate_compute(
    has_win: bool,
    opt: bool,
    hud: bool,
    fade_shown: bool,
    has_main_menu: bool,
    options_shown: bool,
) -> GameGateFlags {
    let in_world = has_win && !opt;
    GameGateFlags {
        in_module: has_win,
        in_world,
        in_game: in_world && !hud,
        at_main_menu: !has_win && has_main_menu,
        options_open: has_win && options_shown,
        screen_fade: has_win && fade_shown,
    }
}

// ---------------------------------------------------------------------------
// Floating-Point Runtime Geometry & State Machines (external to Verus)
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn f32_equals_cs(a: f32, b: f32) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

/// Exact `UiDrawList.SameState` comparison.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ui_cmd_same_state(a: &UiCmdState, b: &UiCmdState) -> bool {
    let fields = a.tex == b.tex
        && a.sampler == b.sampler
        && a.alpha == b.alpha
        && a.off_x == b.off_x
        && a.off_y == b.off_y
        && a.u1 == b.u1
        && a.v0 == b.v0
        && a.clip == b.clip
        && (a.clip == 0 || (a.cx == b.cx && a.cy == b.cy && a.cw == b.cw && a.ch == b.ch))
        && a.occl == b.occl
        && (a.occl == 0
            || (a.hidden == b.hidden
                && a.wx == b.wx
                && a.wy == b.wy
                && a.wz == b.wz
                && a.ax == b.ax
                && a.ay == b.ay))
        && a.circle_clip == b.circle_clip
        && (a.circle_clip == 0
            || (a.circle_x == b.circle_x && a.circle_y == b.circle_y && a.circle_r == b.circle_r));
    cmd_can_merge(a.kind, b.kind, false, fields)
}

/// Diff `src` against `dst` (same length), copying only the minimal changed span `[head..tail)`
/// into `dst`, and returning `(head, tail)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dirty_diff_and_copy_f32(src: &[f32], dst: &mut [f32]) -> (usize, usize) {
    let n = src.len().min(dst.len());
    let mut head = 0usize;
    while head < n && f32_equals_cs(src[head], dst[head]) {
        head += 1;
    }
    if head >= n {
        return (n, n);
    }
    let mut tail = n;
    while tail > head && f32_equals_cs(src[tail - 1], dst[tail - 1]) {
        tail -= 1;
    }
    if tail > head {
        dst[head..tail].copy_from_slice(&src[head..tail]);
    }
    (head, tail)
}

/// `Window.Contains` point-in-rect test.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn point_in_rect_f32(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32) -> bool {
    px >= x && px < x + w && py >= y && py < y + h
}

/// `Window.ClampAxis` floating-point screen clamp.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn clamp_axis_f32(pos: f32, size: f32, viewport: f32) -> f32 {
    let hi = (viewport - size).max(0.0);
    pos.clamp(0.0, hi)
}

/// `Window.CursorAt` built-in chrome check (resize grip, then drag title strip).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn window_chrome_cursor(
    px: f32,
    py: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: f32,
    resizable: bool,
    draggable: bool,
) -> u8 {
    let g = 12.0 * scale;
    if resizable && px >= x + w - g && py >= y + h - g {
        return CHROME_CURSOR_RESIZE;
    }
    if draggable && py < y + 20.0 * scale {
        return CHROME_CURSOR_MOVE;
    }
    CHROME_CURSOR_NONE
}

/// `WindowPlacement.ResolveSize` exact float computation.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn resolve_size_f32(
    vw: i32,
    vh: i32,
    min_w: f32,
    min_h: f32,
    margin: f32,
    has_w: bool,
    stored_w: f32,
    has_h: bool,
    stored_h: f32,
) -> (f32, f32) {
    let max_w = ((vw as f32) - margin).max(80.0);
    let max_h = ((vh as f32) - margin).max(80.0);
    let lo_w = min_w.min(max_w);
    let lo_h = min_h.min(max_h);
    let w = (if has_w { stored_w } else { lo_w }).clamp(lo_w, max_w);
    let h = (if has_h { stored_h } else { lo_h }).clamp(lo_h, max_h);
    (w, h)
}

/// `WindowPlacement.ResolvePosition` exact float computation.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn resolve_position_f32(
    vw: i32,
    vh: i32,
    w: f32,
    h: f32,
    placed: bool,
    stored_x: f32,
    stored_y: f32,
    default_x: f32,
    default_y: f32,
) -> (f32, f32) {
    let rx = if placed { stored_x } else { default_x };
    let ry = if placed { stored_y } else { default_y };
    (
        clamp_axis_f32(rx, w, vw as f32),
        clamp_axis_f32(ry, h, vh as f32),
    )
}

/// Clip a quad against `[clip_x0, clip_x1]` and `[clip_y0, clip_y1]`, re-interpolating UVs.
/// Returns `true` and fills `out` (48 floats = 6 vertices) if visible, else `false`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn clip_quad_floats(
    mut x0: f32,
    mut y0: f32,
    mut x1: f32,
    mut y1: f32,
    mut u0: f32,
    mut v0: f32,
    mut u1: f32,
    mut v1: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    clip_x0: f32,
    clip_x1: f32,
    clip_y0: f32,
    clip_y1: f32,
    out: &mut [f32; QUAD_FLOATS],
) -> bool {
    if y1 > y0 {
        if y1 <= clip_y0 || y0 >= clip_y1 {
            return false;
        }
        if y0 < clip_y0 {
            v0 += (v1 - v0) * (clip_y0 - y0) / (y1 - y0);
            y0 = clip_y0;
        }
        if y1 > clip_y1 {
            v1 -= (v1 - v0) * (y1 - clip_y1) / (y1 - y0);
            y1 = clip_y1;
        }
    }
    if x1 > x0 {
        if x1 <= clip_x0 || x0 >= clip_x1 {
            return false;
        }
        if x0 < clip_x0 {
            u0 += (u1 - u0) * (clip_x0 - x0) / (x1 - x0);
            x0 = clip_x0;
        }
        if x1 > clip_x1 {
            u1 -= (u1 - u0) * (x1 - clip_x1) / (x1 - x0);
            x1 = clip_x1;
        }
    }
    write_vert(out, 0, x0, y0, u0, v0, r, g, b, a);
    write_vert(out, 1, x1, y0, u1, v0, r, g, b, a);
    write_vert(out, 2, x1, y1, u1, v1, r, g, b, a);
    write_vert(out, 3, x0, y0, u0, v0, r, g, b, a);
    write_vert(out, 4, x1, y1, u1, v1, r, g, b, a);
    write_vert(out, 5, x0, y1, u0, v1, r, g, b, a);
    true
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
fn write_vert(
    out: &mut [f32],
    vert_idx: usize,
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) {
    let o = vert_idx * VERTEX_FLOATS;
    out[o] = x;
    out[o + 1] = y;
    out[o + 2] = u;
    out[o + 3] = v;
    out[o + 4] = r;
    out[o + 5] = g;
    out[o + 6] = b;
    out[o + 7] = a;
}

/// Fill rotated glyph sprite quad (48 floats = 6 vertices), matching `VertexBatch.GlyphSprite`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn fill_glyph_sprite_floats(
    w: f32,
    h: f32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    cx: f32,
    cy: f32,
    angle: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    out: &mut [f32; QUAD_FLOATS],
) -> bool {
    if w <= 0.0 {
        return false;
    }
    let hw = w * 0.5;
    let hh = h * 0.5;
    let c = cos_f32(angle);
    let s = sin_f32(angle);
    let tlx = cx - hw * c + hh * s;
    let tly = cy - hw * s - hh * c;
    let trx = cx + hw * c + hh * s;
    let try_ = cy + hw * s - hh * c;
    let brx = cx + hw * c - hh * s;
    let bry = cy + hw * s + hh * c;
    let blx = cx - hw * c - hh * s;
    let bly = cy - hw * s + hh * c;
    write_vert(out, 0, tlx, tly, u0, v0, r, g, b, a);
    write_vert(out, 1, trx, try_, u1, v0, r, g, b, a);
    write_vert(out, 2, brx, bry, u1, v1, r, g, b, a);
    write_vert(out, 3, tlx, tly, u0, v0, r, g, b, a);
    write_vert(out, 4, brx, bry, u1, v1, r, g, b, a);
    write_vert(out, 5, blx, bly, u0, v1, r, g, b, a);
    true
}

/// Emit up to 9 clipped quads (at most 432 floats) for `VertexBatch.NineSlice`.
/// Returns total floats written into `out`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn fill_nine_slice_floats(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    tw: i32,
    th: i32,
    l: i32,
    t: i32,
    r: i32,
    bt: i32,
    scale: f32,
    cr: f32,
    cg: f32,
    cb: f32,
    ca: f32,
    clip_x0: f32,
    clip_x1: f32,
    clip_y0: f32,
    clip_y1: f32,
    out: &mut [f32; NINE_SLICE_MAX_FLOATS],
) -> usize {
    if tw <= 0 || th <= 0 || x1 <= x0 || y1 <= y0 {
        return 0;
    }
    let mut sl = (l as f32) * scale;
    let mut sr = (r as f32) * scale;
    let mut st = (t as f32) * scale;
    let mut sb = (bt as f32) * scale;
    let kx = if sl + sr > x1 - x0 {
        (x1 - x0) / (sl + sr)
    } else {
        1.0
    };
    let ky = if st + sb > y1 - y0 {
        (y1 - y0) / (st + sb)
    } else {
        1.0
    };
    sl *= kx;
    sr *= kx;
    st *= ky;
    sb *= ky;
    let xa = x0 + sl;
    let xb = x1 - sr;
    let ya = y0 + st;
    let yb = y1 - sb;
    let ua = (l as f32) / (tw as f32);
    let ub = 1.0 - (r as f32) / (tw as f32);
    let v_top = 1.0f32;
    let va = 1.0 - (t as f32) / (th as f32);
    let vb = (bt as f32) / (th as f32);
    let v_bot = 0.0f32;
    let xs = [x0, xa, xb, x1];
    let us = [0.0f32, ua, ub, 1.0f32];
    let ys = [y0, ya, yb, y1];
    let vs = [v_top, va, vb, v_bot];
    let mut written = 0usize;
    let mut tmp = [0.0f32; QUAD_FLOATS];
    for j in 0..3 {
        for i in 0..3 {
            if xs[i + 1] > xs[i]
                && ys[j + 1] > ys[j]
                && clip_quad_floats(
                    xs[i], ys[j], xs[i + 1], ys[j + 1], us[i], vs[j], us[i + 1], vs[j + 1], cr,
                    cg, cb, ca, clip_x0, clip_x1, clip_y0, clip_y1, &mut tmp,
                )
            {
                out[written..written + QUAD_FLOATS].copy_from_slice(&tmp);
                written += QUAD_FLOATS;
            }
        }
    }
    written
}

/// Fill one thick line quad (48 floats), returning `false` if degenerate.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn fill_line_floats(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    su: f32,
    sv: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    out: &mut [f32; QUAD_FLOATS],
) -> bool {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = sqrt_f32(dx * dx + dy * dy);
    if len <= 1e-4 || thickness <= 0.0 {
        return false;
    }
    let h = thickness * 0.5 / len;
    let nx = -dy * h;
    let ny = dx * h;
    write_vert(out, 0, x0 + nx, y0 + ny, su, sv, r, g, b, a);
    write_vert(out, 1, x1 + nx, y1 + ny, su, sv, r, g, b, a);
    write_vert(out, 2, x1 - nx, y1 - ny, su, sv, r, g, b, a);
    write_vert(out, 3, x0 + nx, y0 + ny, su, sv, r, g, b, a);
    write_vert(out, 4, x1 - nx, y1 - ny, su, sv, r, g, b, a);
    write_vert(out, 5, x0 - nx, y0 - ny, su, sv, r, g, b, a);
    true
}

/// Fill a `QuadVerts` struct from axis-aligned rect & UV coordinates.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn fill_quad_verts(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> QuadVerts {
    let tl = ShadedVertex { x: x0, y: y0, u: u0, v: v0, r, g, b, a };
    let tr = ShadedVertex { x: x1, y: y0, u: u1, v: v0, r, g, b, a };
    let br = ShadedVertex { x: x1, y: y1, u: u1, v: v1, r, g, b, a };
    let bl = ShadedVertex { x: x0, y: y1, u: u0, v: v1, r, g, b, a };
    QuadVerts {
        verts: [tl, tr, br, tl, br, bl],
    }
}

/// `MenuGear.FaceFor(scale)`: `round(100 * max(1, scale))`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn gear_face_for(scale: f32) -> f32 {
    let s = if scale < 1.0 { 1.0 } else { scale };
    round_ties_even_f32(GEAR_FACE_PX * s)
}

impl MenuGearState {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn layout(&mut self, _vp_w: f32, vp_h: f32, scale: f32, glyph_w: f32, glyph_h: f32) {
        let inset = GEAR_INSET_PX * scale;
        self.w = glyph_w;
        self.h = glyph_h;
        self.x = inset;
        self.y = vp_h - inset - glyph_h;
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        point_in_rect_f32(px, py, self.x, self.y, self.w, self.h)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn badge_rect(&self) -> (f32, f32, f32, f32) {
        let h = self.w * GEAR_BADGE_FRAC * 0.5;
        let cx = self.x + self.w * GEAR_BADGE_AT_X;
        let cy = self.y + self.h * GEAR_BADGE_AT_Y;
        (cx - h, cy - h, cx + h, cy + h)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn tick(&mut self, mut dt: f32) {
        if dt > 0.1 {
            dt = 0.1;
        }
        let k = 1.0 - exp_f32(-GEAR_SETTLE * dt);
        let target = if self.hovered != 0 { 1.0 } else { 0.0 };
        self.bright += (target - self.bright) * k;
        self.spin += (target * GEAR_SPIN_RATE - self.spin) * k;
        self.angle += self.spin * dt;
        let tau = core::f32::consts::TAU;
        if self.angle > tau {
            self.angle -= tau;
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn emit_tint(&self) -> (f32, f32, f32, f32) {
        let t = self.bright;
        (
            GEAR_IDLE_R + (1.0 - GEAR_IDLE_R) * t,
            GEAR_IDLE_G + (1.0 - GEAR_IDLE_G) * t,
            GEAR_IDLE_B + (1.0 - GEAR_IDLE_B) * t,
            GEAR_IDLE_A + (1.0 - GEAR_IDLE_A) * t,
        )
    }
}

impl ThemeTransitionState {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn note_pointer(&mut self, x: i32, y: i32, now_ticks: i64) {
        self.pointer_x = x as f32;
        self.pointer_y = y as f32;
        self.pointer_ticks = now_ticks;
        self.has_pointer = 1;
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn begin_suppress(&mut self) {
        self.suppress_depth = theme_begin_suppress(self.suppress_depth);
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn end_suppress(&mut self) {
        self.suppress_depth = theme_end_suppress(self.suppress_depth);
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn should_defer(&mut self, visual_changed: bool, server_held: bool, knob_on: bool) -> bool {
        let (defer, next_held) = theme_should_defer(
            self.live != 0,
            self.suppress_depth,
            self.server_held != 0,
            server_held,
            visual_changed,
            knob_on,
        );
        self.server_held = u8::from(next_held);
        defer
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn arm(&mut self, accent_rgba: u32, now_ticks: i64, freq: i64) {
        self.accent_r = ((accent_rgba >> 24) & 0xFF) as f32 / 255.0;
        self.accent_g = ((accent_rgba >> 16) & 0xFF) as f32 / 255.0;
        self.accent_b = ((accent_rgba >> 8) & 0xFF) as f32 / 255.0;
        let ptr_age = if self.has_pointer != 0 && freq > 0 {
            (now_ticks - self.pointer_ticks) as f32 / (freq as f32)
        } else {
            f32::MAX
        };
        let from_ptr = self.has_pointer != 0 && (0.0..=THEME_POINTER_FRESH_SEC).contains(&ptr_age);
        self.origin_from_pointer = u8::from(from_ptr);
        if from_ptr {
            self.origin_x = self.pointer_x;
            self.origin_y = self.pointer_y;
        }
        self.pending_capture = 1;
    }

    /// Returns `true` when the caller should invoke the pending commit callback.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn complete_capture(&mut self, w: i32, h: i32, now_ticks: i64) -> bool {
        let (should_commit, next_pending, next_revealing) =
            theme_complete_capture_step(self.pending_capture != 0, self.revealing != 0, w, h);
        if !should_commit {
            return false;
        }
        self.pending_capture = u8::from(next_pending);
        if !next_revealing {
            self.revealing = 0;
            return true;
        }
        self.snap_w = w;
        self.snap_h = h;
        if self.origin_from_pointer == 0 {
            self.origin_x = (w as f32) * 0.5;
            self.origin_y = (h as f32) * 0.5;
        } else {
            self.origin_x = self.origin_x.clamp(0.0, w as f32);
            self.origin_y = self.origin_y.clamp(0.0, h as f32);
        }
        self.start_ticks = now_ticks;
        self.revealing = 1;
        true
    }

    /// Sample active reveal frame. Returns `None` when idle, finished, or resized.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn try_sample(
        &mut self,
        w: i32,
        h: i32,
        now_ticks: i64,
        freq: i64,
    ) -> Option<ThemeTransitionFrame> {
        if self.revealing == 0 || w <= 0 || h <= 0 || w != self.snap_w || h != self.snap_h || freq <= 0 {
            if self.revealing != 0 {
                self.revealing = 0;
            }
            return None;
        }
        let elapsed = (now_ticks - self.start_ticks) as f32 / (freq as f32);
        if elapsed >= THEME_DURATION_SEC {
            self.revealing = 0;
            return None;
        }
        let u = if elapsed <= 0.0 {
            0.0
        } else {
            elapsed / THEME_DURATION_SEC
        };
        let inv = 1.0 - u;
        let ease = 1.0 - inv * inv * inv;
        let min_dim = (w.min(h)) as f32;
        let feather = (min_dim * THEME_FEATHER_FRAC).clamp(THEME_MIN_FEATHER_F32, THEME_MAX_FEATHER_F32);
        let dx = self.origin_x.max((w as f32) - self.origin_x);
        let dy = self.origin_y.max((h as f32) - self.origin_y);
        let max_r = sqrt_f32(dx * dx + dy * dy);
        let radius = -feather + ease * (max_r + 2.0 * feather);
        let fade_in = if u < 0.08 { u / 0.08 } else { 1.0 };
        let fade_out = if u > 0.72 {
            ((1.0 - u) / 0.28).max(0.0)
        } else {
            1.0
        };
        let glow = THEME_PEAK_GLOW * fade_in * fade_out;
        Some(ThemeTransitionFrame {
            origin_x: self.origin_x,
            origin_y: self.origin_y,
            radius,
            feather,
            accent_r: self.accent_r,
            accent_g: self.accent_g,
            accent_b: self.accent_b,
            glow_alpha: glow,
        })
    }

    /// Cancel active reveal; returns `true` if a pending commit callback should be invoked.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cancel(&mut self) -> bool {
        let (should_commit, next_pending, next_revealing) =
            theme_cancel_step(self.pending_capture != 0);
        self.pending_capture = u8::from(next_pending);
        self.revealing = u8::from(next_revealing);
        should_commit
    }
}

/// What the load screen's lines stand on (C# `LoadScreen.Backdrop`): CX's own backdrop, the game's loading screen, which
/// has a bar of its own, or its picture as CX kept it, without that bar.
pub const LOAD_ON_OWN: u8 = 0;
pub const LOAD_ON_GAME: u8 = 1;
pub const LOAD_ON_KEPT: u8 = 2;

/// Compute `LoadScreen.Rebake` bar and skip-hit layout geometry. Over a picture the lines are at the foot of the screen, in
/// the same place whether it is the game's or the kept one.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn load_screen_layout(
    w: f32,
    h: f32,
    scale: f32,
    line_height: f32,
    ascent: f32,
    skip_w: f32,
    on: u8,
    skip_open: bool,
) -> LoadScreenLayout {
    let bar_w = (w * 0.5).min(640.0 * scale);
    let bar_h = 10.0 * scale;
    let bar_x0 = (w - bar_w) * 0.5;
    let picture = on != LOAD_ON_OWN;
    let caption_y = if picture {
        h - line_height * (if skip_open { 3.6 } else { 2.2 })
    } else {
        h * 0.72 - line_height * 0.6
    };
    let bar_y0 = if picture {
        caption_y - ascent - line_height * 0.4 - bar_h
    } else {
        h * 0.72
    };
    let outline = if picture {
        (1.5 * scale).max(1.0)
    } else {
        0.0
    };
    // under the caption; where the bar lies between the two, clear of that
    let skip_y = if picture {
        caption_y + line_height * 1.4
    } else {
        bar_y0 + bar_h + line_height * 0.35 + ascent
    };
    let sx = (w - skip_w) * 0.5;
    LoadScreenLayout {
        bar_w,
        bar_h,
        bar_x0,
        bar_y0,
        caption_y,
        outline,
        skip_y,
        skip_x0: sx - 8.0,
        skip_x1: sx + skip_w + 8.0,
        skip_y0: skip_y - ascent - 4.0,
        skip_y1: skip_y + line_height * 0.5 + 4.0,
    }
}

/// `UiHostService.SyncUiScale`: clamp raw engine GUI scale to `>= 1.0` and apply 0.001 hysteresis.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn gui_scale_sync(raw_scale: f32, current_scale: f32) -> f32 {
    let s = if raw_scale < 1.0 { 1.0 } else { raw_scale };
    let diff = if s >= current_scale {
        s - current_scale
    } else {
        current_scale - s
    };
    if diff < 0.001 { current_scale } else { s }
}

/// `UiHostService.WantFontPx`: clamp `font_knob * gui_scale` into `[min_px, max_px]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn want_font_px(font_knob: f32, gui_scale: f32, min_px: f32, max_px: f32) -> f32 {
    let px = font_knob * gui_scale;
    if px < min_px {
        min_px
    } else if px > max_px {
        max_px
    } else {
        px
    }
}

// ---------------------------------------------------------------------------
// Unit Tests (also run under Miri!)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_grab_slots_lifecycle_and_dispatch_order() {
        let mut g = grab_slots_new();
        assert!(!g.any());
        assert!(!g.set(GRAB_SLOTS, 1));
        assert!(!g.set(0, NO_WINDOW_ID));
        assert!(g.set(1, 10));
        assert!(g.set(3, 10)); // same window grabbing two buttons
        assert!(g.set(2, 20));
        assert!(g.any());

        let orders = [0, 100, 200, 100, 0, 0, 0, 0];
        let mut visited = 0u8;
        // First dispatch: slot 2 (win 20, order 200).
        let (s1, v1) = g.next_dispatch_slot(&orders, visited).unwrap();
        assert_eq!(s1, 2);
        visited = v1;
        // Second dispatch: win 10 (order 100), marks both slot 1 and slot 3 visited.
        let (s2, v2) = g.next_dispatch_slot(&orders, visited).unwrap();
        assert!(s2 == 1 || s2 == 3);
        assert_ne!(v2 & (1 << 1), 0);
        assert_ne!(v2 & (1 << 3), 0);
        // No more unvisited grabbing windows!
        assert_eq!(g.next_dispatch_slot(&orders, v2), None);

        assert_eq!(g.take(2), 20);
        assert_eq!(g.take(2), NO_WINDOW_ID);
        assert_eq!(g.take(99), NO_WINDOW_ID);
        g.clear_window(10);
        assert!(!g.any());

        assert!(g.set(0, 7));
        g.clear();
        assert!(!g.any());
    }

    #[test]
    fn draw_list_plan_dirty_diff_and_batch_geometry() {
        assert_eq!(clamp_vert_count(50, 48), 6);
        assert_eq!(clamp_vert_count(-5, 48), 0);
        assert_eq!(grow_cap(512, 600), Some(1024));
        assert_eq!(grow_cap(512, 2000), Some(2000));
        assert_eq!(quad_float_count(3), Some(144));
        assert_eq!(quad_index_count(3), Some(18));
        assert_eq!(vert_count_from_floats(96), 12);

        let p = draw_list_append_plan(48, 1024, 96, 48, 6).unwrap();
        assert_eq!(p.first_vert, 6);
        assert_eq!(p.new_vert_n, 96);
        assert_eq!(p.need_resize, 0);
        assert_eq!(p.dirty_full, 0);

        let p2 = draw_list_append_plan(96, 96, 96, 48, 6).unwrap();
        assert_eq!(p2.need_resize, 1);
        assert_eq!(p2.dirty_full, 1);
        assert_eq!(p2.new_cap, 192);

        assert_eq!(dirty_span_merge(i32::MAX, 0, 10, 20), (10, 20));
        assert_eq!(dirty_span_merge(10, 20, 5, 15), (5, 20));
        assert_eq!(dirty_span_merge(10, 20, 12, 30), (10, 30));

        assert_eq!(dirty_diff_u32(&[1, 2, 3, 4], &[1, 2, 3, 4]), (4, 4));
        assert_eq!(dirty_diff_u32(&[1, 9, 3, 8, 5], &[1, 2, 3, 4, 5]), (1, 4));

        let mut dst = [0.0f32; 6];
        let src = [0.0, 1.0, 2.0, 3.0, 0.0, 0.0];
        let (h, t) = dirty_diff_and_copy_f32(&src, &mut dst);
        assert_eq!((h, t), (1, 4));
        assert_eq!(dst, src);

        assert!(!cmd_can_merge(DRAW_KIND_ICON_PLT, DRAW_KIND_ICON_PLT, false, true));
        assert!(!cmd_can_merge(0, 0, true, true));
        assert!(cmd_can_merge(0, 0, false, true));

        assert_eq!(batch_flush_floats(48, 96, 48), 192);
        assert_eq!(disc_vert_count(12, true), 36);
        assert_eq!(ring_vert_count(12, true, true, true), 72);
        assert_eq!(ring_vert_count(12, true, true, false), 36);
        assert_eq!(wedge_vert_count(4, true), 12);

        // Clipping a quad against [10, 20] vertically interpolates V cleanly.
        let mut q = [0.0f32; QUAD_FLOATS];
        assert!(clip_quad_floats(
            0.0, 0.0, 10.0, 40.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
            f32::NEG_INFINITY, f32::INFINITY, 10.0, 30.0, &mut q
        ));
        assert!((q[1] - 10.0).abs() < 1e-5);
        assert!((q[3] - 0.25).abs() < 1e-5);
        assert!((q[2 * 8 + 1] - 30.0).abs() < 1e-5);
        assert!((q[2 * 8 + 3] - 0.75).abs() < 1e-5);
        // Out-of-band quad culled.
        assert!(!clip_quad_floats(
            0.0, 0.0, 10.0, 5.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
            f32::NEG_INFINITY, f32::INFINITY, 10.0, 30.0, &mut q
        ));
    }

    #[test]
    fn placement_clamping_and_wire_roundtrip() {
        assert_eq!(clamp_axis_i32(-20, 200, 800), 0);
        assert_eq!(clamp_axis_i32(700, 200, 800), 600);
        assert_eq!(clamp_axis_i32(50, 900, 800), 0);
        assert_eq!(resolve_size_i32(1920, 1080, 100, 80, 40, 500, 400), (500, 400));
        assert_eq!(resolve_rect_i32(800, 600, 100, 100, 20, true, 750, 550, 200, 150, 0, 0), (600, 450, 200, 150));

        let rec = PlacementRecord {
            x: 123,
            y: 456,
            w: 789,
            h: 321,
            placed: 1,
            has_w: 1,
            has_h: 0,
            _pad: 0,
        };
        assert_eq!(placement_roundtrip(rec), Some(rec));
        assert_eq!(decode_placement_record(&[0u8; 4]), None);
        let mut bad = encode_placement_record(rec);
        bad[3] = 0x80; // invalid reserved flag bit
        assert_eq!(decode_placement_record(&bad), None);
    }

    /// A line of text reaches its ascent above the height it is drawn at, and the rest of the line below.
    #[test]
    fn a_load_screens_lines_are_clear_of_the_bar_and_of_each_other() {
        for (w, h, scale, line, ascent) in
            [(1280.0, 720.0, 1.0, 18.0, 14.0), (2544.0, 1378.0, 1.5, 36.0, 28.0), (3840.0, 2160.0, 3.0, 90.0, 74.0)]
        {
            let below = line - ascent;
            let own = load_screen_layout(w, h, scale, line, ascent, 300.0, LOAD_ON_OWN, true);
            assert!(own.caption_y + below <= own.bar_y0, "{own:?}: the caption is on the bar");
            assert!(own.skip_y - ascent >= own.bar_y0 + own.bar_h, "{own:?}: the skip line is on the bar");
            // the game's own picture has its own bar, the kept one CX's
            let art = load_screen_layout(w, h, scale, line, ascent, 300.0, LOAD_ON_GAME, true);
            assert!(art.skip_y - ascent >= art.caption_y + below, "{art:?}: the skip line is on the caption");
            let kept = load_screen_layout(w, h, scale, line, ascent, 300.0, LOAD_ON_KEPT, true);
            assert!(kept.bar_y0 > 0.0 && kept.bar_y0 + kept.bar_h <= kept.caption_y - ascent, "{kept:?}: the bar is on the caption");
            assert_eq!((kept.caption_y, kept.skip_y), (art.caption_y, art.skip_y), "the lines jump when the game's screen goes");
            for l in [own, art, kept] {
                assert!(l.skip_y + below <= h, "{l:?}: the skip line is off the screen");
                assert!(l.skip_y0 <= l.skip_y - ascent && l.skip_y1 >= l.skip_y + below, "{l:?}: a click on it misses it");
            }
        }
    }

    #[test]
    fn gui_frame_gear_attention_theme_and_ttf_guard() {
        let (steps, n) = gui_frame_plan(true);
        assert_eq!(n, 7);
        assert_eq!(steps, [0, 1, 2, 3, 4, 5, 6]);
        let (steps2, n2) = gui_frame_plan(false);
        assert_eq!(n2, 3);
        assert_eq!(&steps2[..3], &[1, 3, 6]);
        assert_eq!(nk_frame_world_step(false), (true, true));
        assert_eq!(nk_frame_world_step(true), (false, true));
        assert_eq!(nk_frame_flush_from_layer(false), LAYER_UNDER_GUI);
        assert_eq!(nk_frame_flush_from_layer(true), LAYER_BELOW_NUI);

        // Attention queue preserves order on in-place update and compaction.
        let mut q = attention_queue_new();
        assert!(!q.badge_shown(true));
        assert_eq!(q.raise(101), Some((0, true)));
        assert_eq!(q.raise(202), Some((1, true)));
        assert_eq!(q.raise(101), Some((0, false)));
        assert_eq!(q.head_owner(), 101);
        assert!(q.badge_shown(true));
        assert!(!q.badge_shown(false));
        assert!(q.clear(101));
        assert_eq!(q.head_owner(), 202);
        assert!(q.clear(202));
        assert_eq!(q.head_owner(), 0);
        assert!(!q.badge_shown(true));

        // Theme transition state machine & radius bounds.
        assert_eq!(theme_feather_px_i32(1000, 500), 24);
        assert_eq!(theme_feather_px_i32(4000, 2000), 64);
        assert_eq!(theme_radius_i32(30, 1000, 0), -30);
        assert_eq!(theme_radius_i32(30, 1000, BPS_ONE), 1030);
        assert_eq!(theme_progress_bps(-100), 0);
        assert_eq!(theme_progress_bps(THEME_DURATION_US), BPS_ONE);

        let mut ts = ThemeTransitionState::default();
        assert!(!ts.should_defer(true, false, true));
        ts.live = 1;
        assert!(ts.should_defer(true, false, true));
        ts.begin_suppress();
        assert!(!ts.should_defer(true, false, true));
        ts.end_suppress();
        assert!(!ts.should_defer(true, true, true));
        assert!(!ts.should_defer(true, false, true)); // release frame
        assert!(ts.should_defer(true, false, true)); // player's next switch
        ts.note_pointer(100, 200, 1_000_000_000);
        ts.arm(0xFF8040FF, 1_100_000_000, 1_000_000_000);
        assert!(ts.complete_capture(1000, 500, 1_100_000_000));
        let f0 = ts.try_sample(1000, 500, 1_100_000_000, 1_000_000_000).unwrap();
        assert_eq!((f0.origin_x, f0.origin_y), (100.0, 200.0));
        assert!((f0.radius + f0.feather).abs() < 1e-3);
        assert_eq!(f0.glow_alpha, 0.0);
        assert!(ts.try_sample(800, 500, 1_100_000_000, 1_000_000_000).is_none());
        assert_eq!(ts.revealing, 0);

        // EngineTtfGuard parameter bounds (exact IEEE 754 f32 bit check).
        assert!(ttf_bake_params_valid_bits(16.0f32.to_bits(), 128));
        assert!(ttf_bake_params_valid_bits(1024.0f32.to_bits(), 65_536));
        assert!(!ttf_bake_params_valid_bits(0.0f32.to_bits(), 10));
        assert!(!ttf_bake_params_valid_bits((-1.0f32).to_bits(), 10));
        assert!(!ttf_bake_params_valid_bits(1024.001f32.to_bits(), 10));
        assert!(!ttf_bake_params_valid_bits(f32::NAN.to_bits(), 10));
        assert!(!ttf_bake_params_valid_bits(f32::INFINITY.to_bits(), 10));
        assert!(!ttf_bake_params_valid_bits(16.0f32.to_bits(), -1));
        assert!(!ttf_bake_params_valid_bits(16.0f32.to_bits(), 65_537));
        assert!(ttf_resource_size_valid(true, 12));
        assert!(!ttf_resource_size_valid(false, 1024));
        assert!(!ttf_resource_size_valid(true, 11));
        assert!(!ttf_resource_size_valid(true, MAX_TTF_RES_BYTES + 1));
        assert_eq!(ttf_guard_decision(false, true, true, true), TTF_ACT_REFUSE);
        assert_eq!(ttf_guard_decision(true, true, true, false), TTF_ACT_REFUSE);
        assert_eq!(ttf_guard_decision(true, true, true, true), TTF_ACT_ALLOW_VALIDATED);
        assert_eq!(ttf_guard_decision(true, false, false, false), TTF_ACT_ALLOW_UNVALIDATED);

        // Resize schedule & game gate.
        assert_eq!(resize_schedule_step(0, 0, true, false, 0, 1000), RESIZE_ACT_NONE);
        assert_eq!(resize_schedule_step(5, 0, true, false, 0, 1000), RESIZE_ACT_ARM);
        assert_eq!(resize_schedule_step(5, 0, true, true, 4999, 1000), RESIZE_ACT_NONE);
        assert_eq!(resize_schedule_step(5, 0, true, true, 5000, 1000), RESIZE_ACT_HALVE);
        assert_eq!(resize_schedule_step(5, 1, true, true, 10000, 1000), RESIZE_ACT_RESTORE);
        assert_eq!(resize_target_width(true, 1920, 0), (960, 1920));
        assert_eq!(resize_target_width(false, 960, 1920), (1920, 1920));

        let gf = game_gate_compute(true, false, false, false, false, false);
        assert!(gf.in_module && gf.in_world && gf.in_game && !gf.at_main_menu);
        let mm = game_gate_compute(false, false, false, false, true, false);
        assert!(!mm.in_module && mm.at_main_menu);
    }
}
