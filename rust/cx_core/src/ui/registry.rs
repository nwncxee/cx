//! Verus-verified window registry rows and the walks planned over them (`managed/Ui/UiHost.cs`, `UiInputService.cs`):
//! which registered windows an input event or a draw layer visits, and in what order. C# keeps the windows and
//! their delegates; it copies each window's flags into a [`WindowRow`], asks for a plan and invokes the windows
//! in the plan's order.
//!
//! An input plan visits windows topmost-first by `Window.Order` ([`input_key`]), a draw plan bottom-first by
//! `Window.Z`, and every plan breaks a tie by registration index, lower first.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::ui::arbiter::{LAYER_ABOVE_NUI, LAYER_BELOW_NUI, LAYER_BIAS, LAYER_UNDER_GUI, takes_before_nui};
#[cfg(verus_keep_ghost)]
use crate::ui::arbiter::{LAYER_POPUP, spec_band_order};

/// One registered window as a walk sees it, copied from `CX.Ui.Window` when the event or the draw starts.
/// Flags are 0 or 1. `band` is `Window.Band`, `draw_band` the frame-latched `Window.DrawBand`; `hit`
/// is `Window.Hit` at the event's point and `esc_area` whether the window names an Escape-closes-NUI area.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WindowRow {
    pub id: u32,
    pub z: i32,
    pub band: u8,
    pub draw_band: u8,
    pub faded: u8,
    pub focusable: u8,
    pub wants_keyboard: u8,
    pub suppress_chords: u8,
    pub captures_pointer: u8,
    pub allows_action_camera: u8,
    pub hit: u8,
    pub esc_area: u8,
    pub pad0: u8,
    pub pad1: u8,
}

/// Most windows one plan takes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ROWS: usize = 4096;

/// Lift that puts every modal window ahead of every other in a pointer route: larger than the whole span of
/// [`input_key`] over every band and every `i32` z (1 << 34).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROUTE_MODAL_LIFT: i64 = 17_179_869_184;

/// Every live window (Escape at the pump, the selective key pass, motion).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_LIVE: u8 = 0;
/// Live windows that withhold chords (`SuppressChords`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_MODAL: u8 = 1;
/// Live windows that do not withhold chords.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_NON_MODAL: u8 = 2;
/// Live keyboard owners (`WantsKeyboard`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_KEYBOARD_OWNER: u8 = 3;
/// Live windows in a band under NUI.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_BELOW_NUI: u8 = 4;
/// Live keyboard owners in a band under NUI.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_BELOW_NUI_OWNER: u8 = 5;
/// Live keyboard owners in the plan's band.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_BAND_OWNER: u8 = 6;
/// Live windows in the plan's band that do not own the keyboard.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_BAND_SELECTIVE: u8 = 7;
/// Live windows asked ahead of the NUI yield ([`takes_before_nui`]).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_CAPTURE: u8 = 8;
/// Every live window, modal ones first (the two-pass pointer route).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_ROUTE: u8 = 9;
/// Live modal windows that do not allow the action camera.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_BLOCKS_ACTION_CAMERA: u8 = 10;
/// Live windows under NUI that name an Escape-closes-NUI area.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_ESC_AREA: u8 = 11;
/// Live windows under the point.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_HIT: u8 = 12;
/// Live focusable windows under the point.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_FOCUSABLE_HIT: u8 = 13;
/// Live windows drawn above engine GUI panels (`BelowNui`, `AboveNui`, `Popup`), topmost-first.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_OVER_GUI: u8 = 14;
/// Windows this frame draws in the plan's band, ascending z.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_DRAW: u8 = 15;
/// Windows whose over-draw runs at the plan's band (under-GUI windows at `LAYER_UNDER_GUI`, the rest at any other),
/// in registration order.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAN_DRAW_OVER: u8 = 16;

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExWindowRow(WindowRow);

    /// `Window.Order` over every `i32` z, without the `int` cast C# applied.
    pub open spec fn spec_input_key(band: u8, z: i32) -> int {
        if band == LAYER_UNDER_GUI {
            (z as int) - (LAYER_BIAS as int)
        } else if band == LAYER_BELOW_NUI {
            z as int
        } else if band == LAYER_ABOVE_NUI {
            (z as int) + (LAYER_BIAS as int)
        } else {
            (z as int) + (LAYER_BIAS as int) + (LAYER_BIAS as int)
        }
    }

    /// Which rows a plan of `kind` visits; `band` is the plan's band where the kind names one.
    pub open spec fn spec_eligible(kind: u8, band: u8, r: WindowRow) -> bool {
        let live = r.faded == 0;
        if kind == PLAN_LIVE {
            live
        } else if kind == PLAN_MODAL {
            live && r.suppress_chords != 0
        } else if kind == PLAN_NON_MODAL {
            live && r.suppress_chords == 0
        } else if kind == PLAN_KEYBOARD_OWNER {
            live && r.wants_keyboard != 0
        } else if kind == PLAN_BELOW_NUI {
            live && r.band < LAYER_ABOVE_NUI
        } else if kind == PLAN_BELOW_NUI_OWNER {
            live && r.wants_keyboard != 0 && r.band < LAYER_ABOVE_NUI
        } else if kind == PLAN_BAND_OWNER {
            live && r.wants_keyboard != 0 && r.band == band
        } else if kind == PLAN_BAND_SELECTIVE {
            live && r.wants_keyboard == 0 && r.band == band
        } else if kind == PLAN_CAPTURE {
            live && ((r.captures_pointer != 0 && r.suppress_chords != 0) || (r.band >= LAYER_ABOVE_NUI && r.hit != 0))
        } else if kind == PLAN_ROUTE {
            live
        } else if kind == PLAN_BLOCKS_ACTION_CAMERA {
            live && r.suppress_chords != 0 && r.allows_action_camera == 0
        } else if kind == PLAN_ESC_AREA {
            live && r.band < LAYER_ABOVE_NUI && r.esc_area != 0
        } else if kind == PLAN_HIT {
            live && r.hit != 0
        } else if kind == PLAN_FOCUSABLE_HIT {
            live && r.focusable != 0 && r.hit != 0
        } else if kind == PLAN_OVER_GUI {
            live && r.band > LAYER_UNDER_GUI
        } else if kind == PLAN_DRAW {
            r.draw_band == band
        } else if kind == PLAN_DRAW_OVER {
            (r.draw_band == LAYER_UNDER_GUI) == (band == LAYER_UNDER_GUI)
        } else {
            false
        }
    }

    /// A row's place in a plan of `kind`: higher visits first.
    pub open spec fn spec_rank(kind: u8, r: WindowRow) -> int {
        if kind == PLAN_DRAW {
            -(r.z as int)
        } else if kind == PLAN_DRAW_OVER {
            0
        } else if kind == PLAN_ROUTE && r.suppress_chords != 0 {
            spec_input_key(r.band, r.z) + (ROUTE_MODAL_LIFT as int)
        } else {
            spec_input_key(r.band, r.z)
        }
    }

    /// Row `a` is visited before row `b`: higher rank, or the same rank and a lower index.
    pub open spec fn spec_before(rows: Seq<WindowRow>, kind: u8, a: int, b: int) -> bool {
        spec_rank(kind, rows[a]) > spec_rank(kind, rows[b])
            || (spec_rank(kind, rows[a]) == spec_rank(kind, rows[b]) && a < b)
    }

    /// Row `i` comes after `prev` (any row, when there is none yet).
    pub open spec fn spec_after(rows: Seq<WindowRow>, kind: u8, has_prev: bool, prev: int, i: int) -> bool {
        !has_prev || spec_before(rows, kind, prev, i)
    }

    /// Row `i` is eligible and still to come after `prev`.
    pub open spec fn spec_candidate(rows: Seq<WindowRow>, kind: u8, band: u8, has_prev: bool, prev: int, i: int) -> bool {
        0 <= i < rows.len() && spec_eligible(kind, band, rows[i]) && spec_after(rows, kind, has_prev, prev, i)
    }

    /// Row `i` is the one a pick returns: eligible, and visited before every other eligible row.
    pub open spec fn spec_is_top(rows: Seq<WindowRow>, kind: u8, band: u8, i: int) -> bool {
        0 <= i < rows.len()
            && spec_eligible(kind, band, rows[i])
            && forall|j: int| 0 <= j < rows.len() && #[trigger] spec_eligible(kind, band, rows[j]) && j != i
                ==> spec_before(rows, kind, i, j)
    }

    pub open spec fn spec_in_prefix(out: Seq<u32>, count: int, i: int) -> bool {
        exists|k: int| #![trigger out[k]] 0 <= k < count && out[k] as int == i
    }

    pub open spec fn spec_last(out: Seq<u32>, count: int) -> int {
        if count > 0 { out[count - 1] as int } else { 0 }
    }

    /// `out[..count]` names eligible rows, each visited before the next.
    pub open spec fn spec_plan_ok(rows: Seq<WindowRow>, kind: u8, band: u8, out: Seq<u32>, count: int) -> bool {
        &&& 0 <= count <= out.len()
        &&& forall|k: int| #![trigger out[k]] 0 <= k < count ==> (out[k] as int) < rows.len()
            && spec_eligible(kind, band, rows[out[k] as int])
        &&& forall|a: int, b: int| #![trigger out[a], out[b]] 0 <= a < b < count
            ==> spec_before(rows, kind, out[a] as int, out[b] as int)
    }

    /// Every eligible row `out[..count]` has not named yet comes after its last entry.
    pub open spec fn spec_settled(rows: Seq<WindowRow>, kind: u8, band: u8, out: Seq<u32>, count: int) -> bool {
        forall|i: int| #![trigger spec_in_prefix(out, count, i)]
            0 <= i < rows.len() && spec_eligible(kind, band, rows[i]) && !spec_in_prefix(out, count, i) ==> spec_after(rows, kind, count > 0, spec_last(out, count), i)
    }

    /// `out[..count]` names every eligible row.
    pub open spec fn spec_plan_complete(rows: Seq<WindowRow>, kind: u8, band: u8, out: Seq<u32>, count: int) -> bool {
        forall|i: int| #![trigger spec_in_prefix(out, count, i)]
            0 <= i < rows.len() && spec_eligible(kind, band, rows[i]) ==> spec_in_prefix(out, count, i)
    }

    /// No window that stops withholding chords is visited before one that withholds them.
    pub open spec fn spec_modal_first(rows: Seq<WindowRow>, out: Seq<u32>, count: int) -> bool {
        forall|a: int, b: int| #![trigger out[a], out[b]] 0 <= a < b < count
            ==> !(rows[out[a] as int].suppress_chords == 0 && rows[out[b] as int].suppress_chords != 0)
    }

    /// The input key is `arbiter`'s band order, the one `Window.Order` is built from.
    pub proof fn lemma_input_key_is_band_order(band: u8, z: i32)
        requires
            band <= LAYER_POPUP,
        ensures
            spec_input_key(band, z) == spec_band_order(band, z),
    {
        if band == LAYER_UNDER_GUI {
            assert(spec_band_order(band, z) == (z as int) - (LAYER_BIAS as int));
        } else if band == LAYER_BELOW_NUI {
            assert(spec_band_order(band, z) == z as int);
        } else if band == LAYER_ABOVE_NUI {
            assert(spec_band_order(band, z) == (z as int) + (LAYER_BIAS as int));
        } else {
            assert(band == LAYER_POPUP);
            assert(spec_band_order(band, z) == (z as int) + 2 * (LAYER_BIAS as int));
        }
    }

    /// Every input plan skips a window under the screen fade; only draw plans may name one.
    pub proof fn lemma_input_plans_skip_faded(kind: u8, band: u8, r: WindowRow)
        requires
            kind < PLAN_DRAW,
            spec_eligible(kind, band, r),
        ensures
            r.faded == 0,
    {
    }

    /// The modal lift outranks any difference of input keys.
    pub proof fn lemma_route_lift(modal: WindowRow, other: WindowRow)
        requires
            modal.suppress_chords != 0,
            other.suppress_chords == 0,
        ensures
            spec_rank(PLAN_ROUTE, modal) > spec_rank(PLAN_ROUTE, other),
    {
    }

    /// Appending the next row keeps a plan ordered.
    pub proof fn lemma_plan_push(rows: Seq<WindowRow>, kind: u8, band: u8, out: Seq<u32>, count: int, best: int)
        requires
            spec_plan_ok(rows, kind, band, out, count),
            count < out.len(),
            0 <= best < rows.len(),
            rows.len() <= MAX_ROWS,
            spec_eligible(kind, band, rows[best]),
            spec_after(rows, kind, count > 0, spec_last(out, count), best),
        ensures
            spec_plan_ok(rows, kind, band, out.update(count, best as u32), count + 1),
    {
        let next = out.update(count, best as u32);
        assert(next[count] as int == best);
        assert forall|k: int| 0 <= k < count + 1 implies (next[k] as int) < rows.len()
            && spec_eligible(kind, band, rows[next[k] as int]) by {
            if k < count {
                assert(next[k] == out[k]);
            }
        }
        assert forall|a: int, b: int| 0 <= a < b < count + 1 implies spec_before(rows, kind, next[a] as int, next[b] as int) by {
            assert(next[a] == out[a]);
            if b < count {
                assert(next[b] == out[b]);
            } else if a < count - 1 {
                assert(spec_before(rows, kind, out[a] as int, out[count - 1] as int));
            }
        }
    }

    /// Appending the first row still to come keeps every unnamed eligible row after the plan's last entry.
    pub proof fn lemma_plan_push_settled(rows: Seq<WindowRow>, kind: u8, band: u8, out: Seq<u32>, count: int, best: int, has_prev: bool, prev: int)
        requires
            has_prev == (count > 0),
            prev == spec_last(out, count),
            0 <= count < out.len(),
            0 <= best < rows.len(),
            rows.len() <= MAX_ROWS,
            spec_settled(rows, kind, band, out, count),
            forall|j: int| #![trigger spec_candidate(rows, kind, band, has_prev, prev, j)]
                spec_candidate(rows, kind, band, has_prev, prev, j) && j != best
                ==> spec_before(rows, kind, best, j),
        ensures
            spec_settled(rows, kind, band, out.update(count, best as u32), count + 1),
    {
        let next = out.update(count, best as u32);
        assert(next[count] as int == best);
        assert(spec_last(next, count + 1) == best);
        assert forall|i: int| 0 <= i < rows.len() && spec_eligible(kind, band, rows[i]) && !spec_in_prefix(next, count + 1, i)
            implies spec_after(rows, kind, count + 1 > 0, spec_last(next, count + 1), i) by {
            if spec_in_prefix(out, count, i) {
                let k = choose|k: int| 0 <= k < count && out[k] as int == i;
                assert(next[k] == out[k]);
                assert(spec_in_prefix(next, count + 1, i));
            }
            if i == best {
                assert(spec_in_prefix(next, count + 1, i));
            }
            assert(!spec_in_prefix(out, count, i));
            assert(spec_candidate(rows, kind, band, has_prev, prev, i));
        }
    }

    /// With no row still to come, every eligible row is already named.
    pub proof fn lemma_plan_stuck_complete(rows: Seq<WindowRow>, kind: u8, band: u8, out: Seq<u32>, count: int, has_prev: bool, prev: int)
        requires
            has_prev == (count > 0),
            prev == spec_last(out, count),
            spec_settled(rows, kind, band, out, count),
            forall|j: int| #![trigger spec_candidate(rows, kind, band, has_prev, prev, j)]
                !spec_candidate(rows, kind, band, has_prev, prev, j),
        ensures
            spec_plan_complete(rows, kind, band, out, count),
    {
        assert forall|i: int| 0 <= i < rows.len() && spec_eligible(kind, band, rows[i])
            implies spec_in_prefix(out, count, i) by {
            if !spec_in_prefix(out, count, i) {
                assert(spec_after(rows, kind, has_prev, prev, i));
                assert(spec_candidate(rows, kind, band, has_prev, prev, i));
            }
        }
    }

    /// A plan as long as the rows names every eligible row: its entries are distinct rows (pigeonhole).
    pub proof fn lemma_full_plan_complete(rows: Seq<WindowRow>, kind: u8, band: u8, out: Seq<u32>, count: int)
        requires
            spec_plan_ok(rows, kind, band, out, count),
            count == rows.len(),
        ensures
            spec_plan_complete(rows, kind, band, out, count),
    {
        assert forall|i: int| 0 <= i < rows.len() && spec_eligible(kind, band, rows[i])
            implies spec_in_prefix(out, count, i) by {
            if !spec_in_prefix(out, count, i) {
                assert forall|a: int, b: int| 0 <= a < b < count implies out[a] != out[b] by {
                    assert(spec_before(rows, kind, out[a] as int, out[b] as int));
                }
                assert forall|k: int| 0 <= k < count implies (out[k] as int) < rows.len() && (out[k] as int) != i by {
                    if out[k] as int == i {
                        assert(spec_in_prefix(out, count, i));
                    }
                }
                lemma_distinct_u32_seq_has_room(out, count, rows.len() as int, i);
            }
        }
    }

    /// Pigeonhole (`db_table::lemma_distinct_seq_has_room` over `u32`): if `seq[0..n]` are distinct
    /// elements of `0..cap` and `missing < cap` is not among them, then `n < cap`.
    pub proof fn lemma_distinct_u32_seq_has_room(seq: Seq<u32>, n: int, cap: int, missing: int)
        requires
            0 <= n <= seq.len(),
            0 <= missing < cap,
            forall|k: int| 0 <= k < n ==> (seq[k] as int) < cap && (seq[k] as int) != missing,
            forall|a: int, b: int| 0 <= a < b < n ==> seq[a] != seq[b],
        ensures
            n < cap,
    {
        let full: Set<int> = vstd::set_lib::set_int_range(0, cap);
        vstd::set_lib::lemma_int_range(0, cap);
        lemma_u32_prefix_set_len(seq, n, cap);
        let img: Set<int> = full.filter(|x: int| exists|k: int| 0 <= k < n && seq[k] as int == x);
        assert(img.subset_of(full.remove(missing))) by {
            assert forall|x: int| img.contains(x) implies full.remove(missing).contains(x) by {
                let k = choose|k: int| 0 <= k < n && seq[k] as int == x;
                assert((seq[k] as int) < cap && (seq[k] as int) != missing);
            }
        }
        vstd::set_lib::lemma_len_subset(img, full.remove(missing));
        assert(full.contains(missing));
        assert(full.remove(missing).len() == (cap - 1) as nat);
    }

    proof fn lemma_u32_prefix_set_len(seq: Seq<u32>, n: int, cap: int)
        requires
            0 <= n <= seq.len(),
            forall|k: int| 0 <= k < n ==> (seq[k] as int) < cap,
            forall|a: int, b: int| 0 <= a < b < n ==> seq[a] != seq[b],
        ensures
            ({
                let img: Set<int> = vstd::set_lib::set_int_range(0, cap).filter(
                    |x: int| exists|k: int| 0 <= k < n && seq[k] as int == x
                );
                img.len() == n as nat
            }),
        decreases n,
    {
        let full: Set<int> = vstd::set_lib::set_int_range(0, cap);
        let img: Set<int> = full.filter(|x: int| exists|k: int| 0 <= k < n && seq[k] as int == x);
        if n == 0 {
            assert(img =~= Set::<int>::empty());
        } else {
            lemma_u32_prefix_set_len(seq, n - 1, cap);
            let prev: Set<int> = full.filter(|x: int| exists|k: int| 0 <= k < n - 1 && seq[k] as int == x);
            let last = seq[n - 1] as int;
            assert(!prev.contains(last)) by {
                if prev.contains(last) {
                    let k = choose|k: int| 0 <= k < n - 1 && seq[k] as int == last;
                    assert(seq[k] == seq[n - 1]);
                }
            }
            assert(img =~= prev.insert(last)) by {
                assert forall|x: int| img.contains(x) <==> prev.insert(last).contains(x) by {
                    if img.contains(x) {
                        let k = choose|k: int| 0 <= k < n && seq[k] as int == x;
                        if k == n - 1 {
                            assert(x == last);
                        } else {
                            assert(prev.contains(x));
                        }
                    } else if prev.insert(last).contains(x) {
                        if x == last {
                            assert(seq[n - 1] as int == x);
                            assert(full.contains(x));
                        } else {
                            let k = choose|k: int| 0 <= k < n - 1 && seq[k] as int == x;
                            assert(0 <= k < n && seq[k] as int == x);
                        }
                    }
                }
            }
        }
    }
}

/// `Window.Order` as the walks compare it, widened so no `i32` z overflows: `z + (band - 1) * LAYER_BIAS`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r as int == spec_input_key(band, z),
))]
pub fn input_key(band: u8, z: i32) -> i64 {
    let zi = z as i64;
    let bias = LAYER_BIAS as i64;
    if band == LAYER_UNDER_GUI {
        zi - bias
    } else if band == LAYER_BELOW_NUI {
        zi
    } else if band == LAYER_ABOVE_NUI {
        zi + bias
    } else {
        zi + bias + bias
    }
}

/// Whether a plan of `kind` visits `row` (`band` is the plan's band where the kind names one); an
/// unknown kind visits nothing.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_eligible(kind, band, *row),
))]
pub fn eligible(kind: u8, band: u8, row: &WindowRow) -> bool {
    let live = row.faded == 0;
    if kind == PLAN_LIVE {
        live
    } else if kind == PLAN_MODAL {
        live && row.suppress_chords != 0
    } else if kind == PLAN_NON_MODAL {
        live && row.suppress_chords == 0
    } else if kind == PLAN_KEYBOARD_OWNER {
        live && row.wants_keyboard != 0
    } else if kind == PLAN_BELOW_NUI {
        live && row.band < LAYER_ABOVE_NUI
    } else if kind == PLAN_BELOW_NUI_OWNER {
        live && row.wants_keyboard != 0 && row.band < LAYER_ABOVE_NUI
    } else if kind == PLAN_BAND_OWNER {
        live && row.wants_keyboard != 0 && row.band == band
    } else if kind == PLAN_BAND_SELECTIVE {
        live && row.wants_keyboard == 0 && row.band == band
    } else if kind == PLAN_CAPTURE {
        live && takes_before_nui(row.captures_pointer != 0, row.suppress_chords != 0, row.band, row.hit != 0)
    } else if kind == PLAN_ROUTE {
        live
    } else if kind == PLAN_BLOCKS_ACTION_CAMERA {
        live && row.suppress_chords != 0 && row.allows_action_camera == 0
    } else if kind == PLAN_ESC_AREA {
        live && row.band < LAYER_ABOVE_NUI && row.esc_area != 0
    } else if kind == PLAN_HIT {
        live && row.hit != 0
    } else if kind == PLAN_FOCUSABLE_HIT {
        live && row.focusable != 0 && row.hit != 0
    } else if kind == PLAN_OVER_GUI {
        live && row.band > LAYER_UNDER_GUI
    } else if kind == PLAN_DRAW {
        row.draw_band == band
    } else if kind == PLAN_DRAW_OVER {
        (row.draw_band == LAYER_UNDER_GUI) == (band == LAYER_UNDER_GUI)
    } else {
        false
    }
}

/// A row's place in a plan of `kind`, higher first: the input key, lifted for a modal window in a pointer
/// route; minus z for a draw; one shared rank (registration order) for the over-draw.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r as int == spec_rank(kind, *row),
))]
pub fn rank(kind: u8, row: &WindowRow) -> i64 {
    if kind == PLAN_DRAW {
        -(row.z as i64)
    } else if kind == PLAN_DRAW_OVER {
        0
    } else if kind == PLAN_ROUTE && row.suppress_chords != 0 {
        input_key(row.band, row.z) + ROUTE_MODAL_LIFT
    } else {
        input_key(row.band, row.z)
    }
}

/// The eligible row visited first among those still to come after `prev` (after none when `!has_prev`),
/// or `None` when none is left.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        rows.len() <= MAX_ROWS,
        has_prev ==> (prev as int) < rows.len(),
    ensures
        match r {
            Some(best) => {
                &&& (best as int) < rows.len()
                &&& spec_candidate(rows@, kind, band, has_prev, prev as int, best as int)
                &&& forall|j: int| #![trigger spec_candidate(rows@, kind, band, has_prev, prev as int, j)]
                    spec_candidate(rows@, kind, band, has_prev, prev as int, j) && j != best as int
                    ==> spec_before(rows@, kind, best as int, j)
            }
            None => forall|j: int| #![trigger spec_candidate(rows@, kind, band, has_prev, prev as int, j)]
                !spec_candidate(rows@, kind, band, has_prev, prev as int, j),
        }
))]
pub fn next_after(rows: &[WindowRow], kind: u8, band: u8, has_prev: bool, prev: usize) -> Option<usize> {
    let n = rows.len();
    let prev_rank: i64 = if has_prev { rank(kind, &rows[prev]) } else { 0 };
    let mut found = false;
    let mut best: usize = 0;
    let mut best_rank: i64 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == rows.len(),
                n <= MAX_ROWS,
                i <= n,
                has_prev ==> (prev as int) < (n as int),
                has_prev ==> prev_rank as int == spec_rank(kind, rows@[prev as int]),
                found ==> ((best as int) < (i as int)
                    && spec_candidate(rows@, kind, band, has_prev, prev as int, best as int)
                    && best_rank as int == spec_rank(kind, rows@[best as int])),
                forall|j: int| #![trigger spec_candidate(rows@, kind, band, has_prev, prev as int, j)]
                    0 <= j < (i as int) && spec_candidate(rows@, kind, band, has_prev, prev as int, j)
                    ==> found && (j == best as int || spec_before(rows@, kind, best as int, j)),
            ]);
            verus_builtin::decreases(n - i);
        });
        if eligible(kind, band, &rows[i]) {
            let ki = rank(kind, &rows[i]);
            let after = !has_prev || ki < prev_rank || (ki == prev_rank && prev < i);
            if after && (!found || ki > best_rank) {
                found = true;
                best = i;
                best_rank = ki;
            }
        }
        i += 1;
    }
    if found { Some(best) } else { None }
}

/// Write the rows a plan of `kind` visits into `out`, in visiting order, and return how many: every
/// eligible row once, each before every row it outranks. `out` holds at least one slot per row.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        rows.len() <= MAX_ROWS,
        old(out)@.len() >= rows.len(),
    ensures
        final(out)@.len() == old(out)@.len(),
        r <= rows.len(),
        spec_plan_ok(rows@, kind, band, final(out)@, r as int),
        spec_plan_complete(rows@, kind, band, final(out)@, r as int),
))]
pub fn plan_into(rows: &[WindowRow], kind: u8, band: u8, out: &mut [u32]) -> usize {
    let n = rows.len();
    let mut count: usize = 0;
    let mut done = false;
    let mut step: usize = 0;
    while step < n && !done {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == rows.len(),
                n <= MAX_ROWS,
                out@.len() == old(out)@.len(),
                out@.len() >= n,
                step <= n,
                count <= step,
                !done ==> count == step,
                spec_plan_ok(rows@, kind, band, out@, count as int),
                spec_settled(rows@, kind, band, out@, count as int),
                done ==> spec_plan_complete(rows@, kind, band, out@, count as int),
            ]);
            verus_builtin::decreases(n - step);
        });
        let has_prev = count > 0;
        let prev: usize = if has_prev { out[count - 1] as usize } else { 0 };
        match next_after(rows, kind, band, has_prev, prev) {
            Some(best) => {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(prev as int == spec_last(out@, count as int));
                    assert(spec_candidate(rows@, kind, band, has_prev, prev as int, best as int));
                    lemma_plan_push(rows@, kind, band, out@, count as int, best as int);
                    lemma_plan_push_settled(rows@, kind, band, out@, count as int, best as int, has_prev, prev as int);
                }
                out[count] = best as u32;
                count += 1;
            }
            None => {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(prev as int == spec_last(out@, count as int));
                    lemma_plan_stuck_complete(rows@, kind, band, out@, count as int, has_prev, prev as int);
                }
                done = true;
            }
        }
        step += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        if !done {
            lemma_full_plan_complete(rows@, kind, band, out@, count as int);
        }
    }
    count
}

/// The pointer route (`UiHost.Route`): every live window once, every modal window before every other, each
/// group topmost-first -- the two passes C# made, planned as one.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        rows.len() <= MAX_ROWS,
        old(out)@.len() >= rows.len(),
    ensures
        final(out)@.len() == old(out)@.len(),
        r <= rows.len(),
        spec_plan_ok(rows@, PLAN_ROUTE, LAYER_UNDER_GUI, final(out)@, r as int),
        spec_plan_complete(rows@, PLAN_ROUTE, LAYER_UNDER_GUI, final(out)@, r as int),
        spec_modal_first(rows@, final(out)@, r as int),
))]
pub fn plan_route(rows: &[WindowRow], out: &mut [u32]) -> usize {
    let count = plan_into(rows, PLAN_ROUTE, LAYER_UNDER_GUI, out);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|a: int, b: int| 0 <= a < b < (count as int) implies
            !(rows@[out@[a] as int].suppress_chords == 0 && rows@[out@[b] as int].suppress_chords != 0) by {
            assert(spec_before(rows@, PLAN_ROUTE, out@[a] as int, out@[b] as int));
            if rows@[out@[a] as int].suppress_chords == 0 && rows@[out@[b] as int].suppress_chords != 0 {
                lemma_route_lift(rows@[out@[b] as int], rows@[out@[a] as int]);
            }
        }
    }
    count
}

/// The row a plan of `kind` would visit first (`UiHost.HitTest`, the keyboard owner, the Escape area), or
/// `None` when no row is eligible; a tie goes to the lower index, as C#'s first-wins scans did.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        rows.len() <= MAX_ROWS,
    ensures
        match r {
            Some(i) => spec_is_top(rows@, kind, band, i as int),
            None => forall|j: int| #![trigger spec_eligible(kind, band, rows@[j])]
                0 <= j < rows@.len() ==> !spec_eligible(kind, band, rows@[j]),
        }
))]
pub fn pick_top(rows: &[WindowRow], kind: u8, band: u8) -> Option<usize> {
    let top = next_after(rows, kind, band, false, 0);
    #[cfg(verus_keep_ghost)]
    proof! {
        match top {
            Some(i) => {
                assert forall|j: int| 0 <= j < rows@.len() && spec_eligible(kind, band, rows@[j]) && j != i as int
                    implies spec_before(rows@, kind, i as int, j) by {
                    assert(spec_candidate(rows@, kind, band, false, 0, j));
                }
            }
            None => {
                assert forall|j: int| 0 <= j < rows@.len() implies !spec_eligible(kind, band, rows@[j]) by {
                    assert(!spec_candidate(rows@, kind, band, false, 0, j));
                }
            }
        }
    }
    top
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::arbiter::{LAYER_POPUP, band_order};

    fn row(z: i32, band: u8) -> WindowRow {
        WindowRow { z, band, draw_band: band, ..WindowRow::default() }
    }

    fn plan(rows: &[WindowRow], kind: u8, band: u8) -> ([u32; 64], usize) {
        let mut out = [u32::MAX; 64];
        let n = plan_into(rows, kind, band, &mut out);
        (out, n)
    }

    #[test]
    fn row_layout_matches_the_csharp_mirror() {
        assert_eq!(core::mem::size_of::<WindowRow>(), 20);
        assert_eq!(core::mem::align_of::<WindowRow>(), 4);
    }

    #[test]
    fn input_key_pins_window_order() {
        assert_eq!(input_key(LAYER_BELOW_NUI, 50), 50);
        assert_eq!(input_key(LAYER_ABOVE_NUI, -50), 268_435_406);
        assert_eq!(input_key(LAYER_UNDER_GUI, 5), -268_435_451);
        assert_eq!(input_key(LAYER_POPUP, 7), 536_870_919);
        assert_eq!(input_key(LAYER_POPUP, i32::MAX), 2_684_354_559);
        assert_eq!(input_key(LAYER_UNDER_GUI, i32::MIN), -2_415_919_104);
        assert!(input_key(LAYER_BELOW_NUI, 50) < input_key(LAYER_ABOVE_NUI, -50));
        assert!(ROUTE_MODAL_LIFT > input_key(LAYER_POPUP, i32::MAX) - input_key(LAYER_UNDER_GUI, i32::MIN));
        for band in LAYER_UNDER_GUI..=LAYER_POPUP {
            for z in [-(LAYER_BIAS), -1000, -1, 0, 1, 1000, LAYER_BIAS] {
                assert_eq!(input_key(band, z), band_order(band, z), "band {band} z {z}");
            }
        }
    }

    #[test]
    fn input_walks_visit_bands_topmost_first() {
        // Below-NUI z 10, popup z 1, above-NUI z 5, under-GUI z 99: popup, above-NUI, below-NUI, under-GUI.
        let rows = [row(10, LAYER_BELOW_NUI), row(1, LAYER_POPUP), row(5, LAYER_ABOVE_NUI), row(99, LAYER_UNDER_GUI)];
        let (out, n) = plan(&rows, PLAN_LIVE, 0);
        assert_eq!(&out[..n], &[1, 2, 0, 3]);
        let (out, n) = plan(&rows, PLAN_BELOW_NUI, 0);
        assert_eq!(&out[..n], &[0, 3]);
    }

    #[test]
    fn faded_windows_skip_input_but_still_draw() {
        let mut rows = [row(1, LAYER_BELOW_NUI), row(2, LAYER_BELOW_NUI)];
        rows[0].faded = 1;
        rows[0].hit = 1;
        rows[1].hit = 1;
        let (out, n) = plan(&rows, PLAN_LIVE, 0);
        assert_eq!(&out[..n], &[1]);
        let (out, n) = plan(&rows, PLAN_DRAW, LAYER_BELOW_NUI);
        assert_eq!(&out[..n], &[0, 1]);
        rows[1].z = 0;
        assert_eq!(pick_top(&rows, PLAN_HIT, 0), Some(1));
        for kind in PLAN_LIVE..PLAN_DRAW {
            let (out, n) = plan(&rows, kind, LAYER_BELOW_NUI);
            assert!(!out[..n].contains(&0), "kind {kind} visited a faded window");
        }
    }

    #[test]
    fn route_offers_modal_windows_first() {
        // Old UiHost.Route: pass 0 modal windows topmost-first, pass 1 the rest topmost-first.
        let mut rows = [row(9, LAYER_ABOVE_NUI), row(1, LAYER_BELOW_NUI), row(3, LAYER_BELOW_NUI), row(4, LAYER_UNDER_GUI)];
        rows[1].suppress_chords = 1;
        rows[2].suppress_chords = 1;
        let mut out = [u32::MAX; 8];
        let n = plan_route(&rows, &mut out);
        assert_eq!(&out[..n], &[2, 1, 0, 3]);
        let (out, n) = plan(&rows, PLAN_LIVE, 0);
        assert_eq!(&out[..n], &[0, 2, 1, 3]);
        let (out, n) = plan(&rows, PLAN_MODAL, 0);
        assert_eq!(&out[..n], &[2, 1]);
        let (out, n) = plan(&rows, PLAN_NON_MODAL, 0);
        assert_eq!(&out[..n], &[0, 3]);
    }

    #[test]
    fn escape_asks_band_owners_before_selective_windows() {
        let mut rows = [
            row(1, LAYER_ABOVE_NUI),
            row(5, LAYER_ABOVE_NUI),
            row(2, LAYER_POPUP),
            row(9, LAYER_BELOW_NUI),
            row(4, LAYER_BELOW_NUI),
        ];
        rows[0].wants_keyboard = 1;
        rows[3].wants_keyboard = 1;
        assert_eq!(pick_top(&rows, PLAN_BAND_OWNER, LAYER_ABOVE_NUI), Some(0));
        assert_eq!(pick_top(&rows, PLAN_BAND_OWNER, LAYER_POPUP), None);
        let (out, n) = plan(&rows, PLAN_BAND_SELECTIVE, LAYER_ABOVE_NUI);
        assert_eq!(&out[..n], &[1]);
        let (out, n) = plan(&rows, PLAN_BAND_SELECTIVE, LAYER_POPUP);
        assert_eq!(&out[..n], &[2]);
        assert_eq!(pick_top(&rows, PLAN_BELOW_NUI_OWNER, 0), Some(3));
        assert_eq!(pick_top(&rows, PLAN_KEYBOARD_OWNER, 0), Some(0));
        let (out, n) = plan(&rows, PLAN_BELOW_NUI, 0);
        assert_eq!(&out[..n], &[3, 4]);
    }

    #[test]
    fn capture_matches_takes_before_nui() {
        for band in LAYER_UNDER_GUI..=LAYER_POPUP {
            for bits in 0u8..8 {
                let mut r = row(0, band);
                r.captures_pointer = bits & 1;
                r.suppress_chords = (bits >> 1) & 1;
                r.hit = (bits >> 2) & 1;
                let want = takes_before_nui(r.captures_pointer != 0, r.suppress_chords != 0, band, r.hit != 0);
                assert_eq!(eligible(PLAN_CAPTURE, 0, &r), want, "band {band} bits {bits}");
                r.faded = 1;
                assert!(!eligible(PLAN_CAPTURE, 0, &r));
            }
        }
    }

    #[test]
    fn draw_is_ascending_z_and_over_draw_keeps_registration_order() {
        let rows = [row(5, LAYER_BELOW_NUI), row(-1, LAYER_BELOW_NUI), row(3, LAYER_BELOW_NUI), row(7, LAYER_UNDER_GUI)];
        let (out, n) = plan(&rows, PLAN_DRAW, LAYER_BELOW_NUI);
        assert_eq!(&out[..n], &[1, 2, 0]);
        let (out, n) = plan(&rows, PLAN_DRAW, LAYER_UNDER_GUI);
        assert_eq!(&out[..n], &[3]);
        let (out, n) = plan(&rows, PLAN_DRAW, LAYER_POPUP);
        assert_eq!(n, 0);
        let (out2, n2) = plan(&rows, PLAN_DRAW_OVER, LAYER_UNDER_GUI);
        assert_eq!(&out2[..n2], &[3]);
        let (out2, n2) = plan(&rows, PLAN_DRAW_OVER, LAYER_POPUP);
        assert_eq!(&out2[..n2], &[0, 1, 2]);
        assert_eq!(out[0], u32::MAX);
    }

    #[test]
    fn ties_go_to_the_lower_index() {
        let mut rows = [row(4, LAYER_BELOW_NUI), row(4, LAYER_BELOW_NUI)];
        rows[0].hit = 1;
        rows[1].hit = 1;
        let (out, n) = plan(&rows, PLAN_LIVE, 0);
        assert_eq!(&out[..n], &[0, 1]);
        let (out, n) = plan(&rows, PLAN_DRAW, LAYER_BELOW_NUI);
        assert_eq!(&out[..n], &[0, 1]);
        assert_eq!(pick_top(&rows, PLAN_HIT, 0), Some(0));
    }

    #[test]
    fn picks_and_gates() {
        let mut rows = [row(1, LAYER_BELOW_NUI), row(2, LAYER_BELOW_NUI), row(3, LAYER_BELOW_NUI)];
        rows[0].hit = 1;
        rows[0].focusable = 1;
        rows[1].hit = 1;
        rows[2].focusable = 1;
        assert_eq!(pick_top(&rows, PLAN_HIT, 0), Some(1));
        assert_eq!(pick_top(&rows, PLAN_FOCUSABLE_HIT, 0), Some(0));
        assert_eq!(pick_top(&rows[2..], PLAN_HIT, 0), None);

        rows[0].suppress_chords = 1;
        rows[0].allows_action_camera = 1;
        assert_eq!(pick_top(&rows, PLAN_MODAL, 0), Some(0));
        assert_eq!(pick_top(&rows, PLAN_BLOCKS_ACTION_CAMERA, 0), None);
        rows[0].allows_action_camera = 0;
        assert_eq!(pick_top(&rows, PLAN_BLOCKS_ACTION_CAMERA, 0), Some(0));
        rows[0].faded = 1;
        assert_eq!(pick_top(&rows, PLAN_MODAL, 0), None);
    }

    #[test]
    fn escape_area_takes_the_topmost_window_under_nui() {
        let mut rows = [row(1, LAYER_BELOW_NUI), row(9, LAYER_ABOVE_NUI), row(5, LAYER_BELOW_NUI), row(7, LAYER_UNDER_GUI)];
        for r in &mut rows {
            r.esc_area = 1;
        }
        rows[2].faded = 1;
        assert_eq!(pick_top(&rows, PLAN_ESC_AREA, 0), Some(0));
        rows[0].esc_area = 0;
        assert_eq!(pick_top(&rows, PLAN_ESC_AREA, 0), Some(3));
    }

    #[test]
    fn over_gui_visits_panels_above_engine_gui_and_skips_under_gui_and_faded() {
        let mut rows = [
            row(10, LAYER_BELOW_NUI),
            row(1, LAYER_POPUP),
            row(5, LAYER_ABOVE_NUI),
            row(99, LAYER_UNDER_GUI),
            row(50, LAYER_BELOW_NUI),
        ];
        rows[4].faded = 1;
        let (out, n) = plan(&rows, PLAN_OVER_GUI, 0);
        assert_eq!(&out[..n], &[1, 2, 0]);
        assert!(!out[..n].contains(&3));
        assert!(!out[..n].contains(&4));
    }

    #[test]
    fn unknown_kind_and_no_rows_plan_nothing() {
        let rows = [row(1, LAYER_BELOW_NUI)];
        let (_, n) = plan(&rows, PLAN_DRAW_OVER + 1, 0);
        assert_eq!(n, 0);
        assert_eq!(pick_top(&rows, 200, 0), None);
        let (_, n) = plan(&[], PLAN_LIVE, 0);
        assert_eq!(n, 0);
    }

    #[test]
    fn a_full_plan_is_a_sorted_permutation() {
        let mut rows = [WindowRow::default(); 40];
        for (i, r) in rows.iter_mut().enumerate() {
            let i = i as i32;
            *r = row((i * 37) % 23 - 11, (i % 4) as u8);
        }
        let (out, n) = plan(&rows, PLAN_LIVE, 0);
        assert_eq!(n, 40);
        let mut seen = [false; 40];
        for &o in &out[..n] {
            assert!(!seen[o as usize]);
            seen[o as usize] = true;
        }
        for pair in out[..n].windows(2) {
            let (a, b) = (&rows[pair[0] as usize], &rows[pair[1] as usize]);
            let (ka, kb) = (input_key(a.band, a.z), input_key(b.band, b.z));
            assert!(ka > kb || (ka == kb && pair[0] < pair[1]));
        }
    }
}

