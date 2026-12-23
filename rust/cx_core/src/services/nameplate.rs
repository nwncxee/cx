//! Verus-verified overhead nameplate and chat-bubble layout, fade, ordering,
//! override-placement, channel-rule, and band-caption generation logic
//! (`managed/Services/Nameplate/PlateLayout.cs`, `NameplateNative.cs`,
//! `NameplateService.cs`, `BandWords.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The vanilla health bands (`0..6`), matching `damagelevels.2da` rows `0..5`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAND_COUNT: usize = 6;

/// Sentinel colour meaning a band-caption char carried no `<cRGB>` tag (`PlateLayout.BandUntagged`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAND_UNTAGGED: u32 = 0x0100_0000;

/// Packed RGB meaning plain / untagged white (`PlateLayout.Plain`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAIN: u32 = 0x00FF_FFFF;

/// Maximum tracked nameplate/bubble entries (`PlateTable.MaxEntries`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ENTRIES: usize = 64;

/// Maximum queued lines per bubble (`PlateTable.MaxLines`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LINES: usize = 4;

/// Maximum wrapped lines per bubble line (`PlateTable.MaxWrapped`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_WRAPPED: usize = 32;

/// Maximum override paragraphs (`PlateTable.MaxParas`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PARAS: usize = 6;

/// Maximum name lines a portrait grows with (`PlateLayout.PortraitMaxLines`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PORTRAIT_MAX_LINES: i32 = 2;

/// Consecutive spaces treated as a line break in `BreakName` (`PlateLayout.SpacesPerBreak`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPACES_PER_BREAK: usize = 3;

/// Minimum name length before `BreakTitles` splits bracketed titles (`PlateLayout.TitleMinChars`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TITLE_MIN_CHARS: usize = 24;

/// Bit flags for `nameplate.speaker` (`NameplateKnobs.SpeakerName` / `SpeakerPortrait`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPEAKER_NAME: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPEAKER_PORTRAIT: i32 = 2;

/// Object type bytes (`NameplateNative.TypeCreature` .. `TypeDoor`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_CREATURE: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_ITEM: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_PLACEABLE: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TYPE_DOOR: u8 = 10;

/// Bitmask (`0x680` -> types 7, 9, 10) for engine-prefixed `[speaker]: ` chat lines.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPEAKER_PREFIX_MASK: u32 = 0x680;

/// Default vanilla text-bubble mode restored when none was ever observed (`NameplateService.DefaultEngineMode`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEFAULT_ENGINE_MODE: i32 = 2;

/// Maximum rows read from `damagelevels.2da` (`BandWords.MaxRows`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAND_WORDS_MAX_ROWS: usize = 256;

/// Float constants mirroring `PlateLayout.cs` and `NameplateNative.cs`.
pub const PAD_PX: f32 = 4.0;
pub const PORTRAIT_GAP_PX: f32 = 8.0;
pub const PORTRAIT_ASPECT: f32 = 0.64;
pub const GUI_SCALE_EPSILON: f32 = 0.09;
pub const MIN_TAU_MS: f32 = 20.0;
pub const SNAP_PX: f32 = 0.5;
pub const NAME_GAP_PX: f32 = 2.0;
pub const FIXED_DECAY_EPSILON: f32 = 0.15;
pub const DECAY_PER_CHAR: f32 = 0.15;
pub const DECAY_MIN: f32 = 4.0;
pub const DECAY_MAX: f32 = 12.0;
pub const HOLD_FRACTION: f32 = 0.75;

/// Which existing plate line an `ObjectTextBubbleOverride` segment splices into (`PlateSplice`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum PlateSplice {
    #[default]
    None = 0,
    NameFirst = 1,
    NameLast = 2,
    BandFirst = 3,
    BandLast = 4,
}

/// C ABI result of `place_override` (`PlateLayout.PlaceOverride`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OverridePlacement {
    pub splice: u8,
    pub show_name: u8,
    pub show_band: u8,
    pub _pad: u8,
    pub splice_idx: i32,
    pub pre_from: i32,
    pub pre_to: i32,
    pub post_from: i32,
    pub post_to: i32,
}

/// C ABI result of `card_parts` (`PlateLayout.CardParts`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CardPartsResult {
    pub is_card: u8,
    pub name: u8,
    pub portrait: u8,
    pub _pad: u8,
}

/// Exact C ABI mirror of C# `PlateMetrics`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PlateMetrics {
    pub w: f32,
    pub h: f32,
    pub portrait_x: f32,
    pub portrait_y: f32,
    pub portrait_size: f32,
    pub name_x: f32,
    pub name_y: f32,
    pub band_x: f32,
    pub band_y: f32,
    pub text_w: f32,
    pub pre_y: f32,
    pub post_y: f32,
}

/// Exact C ABI mirror of C# `CardMetrics`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CardMetrics {
    pub w: f32,
    pub h: f32,
    pub portrait_w: f32,
    pub portrait_h: f32,
    pub col_x: f32,
    pub body_y: f32,
}

/// Per-channel emphasis (`NameplateService.ChannelStyle`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ChannelStyleSpec {
    pub rgb: u32,
    pub alpha: f32,
    pub shear: f32,
}

/// Generation tracker for `BandWords` TLK/2DA cache invalidation.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BandGenTracker {
    pub generation: i32,
    pub seen_generation: i32,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExPlateSplice(PlateSplice);

#[verifier::external_type_specification]
pub struct ExOverridePlacement(OverridePlacement);

#[verifier::external_type_specification]
pub struct ExCardPartsResult(CardPartsResult);

#[verifier::external_type_specification]
pub struct ExBandGenTracker(BandGenTracker);

} // verus!

impl Default for BandGenTracker {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

impl BandGenTracker {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            generation: 0,
            seen_generation: -1,
        }
    }

    /// Mark the cached band words stale.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            old(self).generation < i32::MAX ==> final(self).generation == old(self).generation + 1,
            old(self).generation == i32::MAX ==> final(self).generation == 0,
            final(self).seen_generation == old(self).seen_generation,
    ))]
    pub fn mark_stale(&mut self) {
        if self.generation < i32::MAX {
            self.generation += 1;
        } else {
            self.generation = 0;
        }
    }

    /// Returns `true` when the cache needs to be re-resolved.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <==> (self.seen_generation != self.generation),
    ))]
    pub const fn is_stale(&self) -> bool {
        self.seen_generation != self.generation
    }

    /// Mark the cache synchronized to `gen_snapshot`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).seen_generation == gen_snapshot,
            final(self).generation == old(self).generation,
    ))]
    pub fn mark_synced(&mut self, gen_snapshot: i32) {
        self.seen_generation = gen_snapshot;
    }
}

/// Chat channels that bubble (`NameplateNative.ChannelBubbles`).
/// Server message (5), `0x0c`, and `0x0f` never bubble.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (channel != 5 && channel != 0x0c && channel != 0x0f),
))]
pub const fn channel_bubbles(channel: i32) -> bool {
    channel != 5 && channel != 0x0c && channel != 0x0f
}

/// Object types whose chat lines carry the engine's `[speaker]: ` prefix (`NameplateNative.SpeakerPrefixed`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (obj_type == 7 || obj_type == TYPE_PLACEABLE || obj_type == TYPE_DOOR),
))]
pub const fn speaker_prefixed(obj_type: u8) -> bool {
    // Matches the 0x680 object-type bitmask (7=trigger, 9=placeable, 10=door).
    obj_type == 7 || obj_type == TYPE_PLACEABLE || obj_type == TYPE_DOOR
}

/// [`draw_gate`]: neither plates nor bubbles draw.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_HIDDEN: u8 = 0;
/// [`draw_gate`]: chat bubbles draw, name plates do not.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_BUBBLES: u8 = 1;
/// [`draw_gate`]: plates and bubbles draw.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GATE_ALL: u8 = 2;

/// Master draw gate for plates and bubbles (`NameplateService.DrawGate`). A cutscene keeps its spoken lines:
/// `CClientExoAppInternal::SetCutsceneMode` hides the HUD panels and `CNWCArea::HiliteAreaObjects` refuses the
/// Tab names, but `CNWCObject::UpdatePopUpBubble` goes on showing speech.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == GATE_HIDDEN <==> (!(in_game || in_world) || options_open || free_cam),
        r == GATE_BUBBLES <==> ((in_game || in_world) && !options_open && !free_cam && cutscene),
        r == GATE_ALL <==> ((in_game || in_world) && !options_open && !free_cam && !cutscene),
))]
pub const fn draw_gate(
    in_game: bool,
    in_world: bool,
    options_open: bool,
    free_cam: bool,
    cutscene: bool,
) -> u8 {
    if !(in_game || in_world) || options_open || free_cam {
        GATE_HIDDEN
    } else if cutscene {
        GATE_BUBBLES
    } else {
        GATE_ALL
    }
}

/// Effective mode forwarded to `SetChatBubbleMode` when armed.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        suppressed ==> r == 0,
        !suppressed ==> r == requested,
))]
pub const fn effective_bubble_mode(suppressed: bool, requested: i32) -> i32 {
    if suppressed { 0 } else { requested }
}

/// Mode passed to `SetChatBubbleMode` when disabling nameplate suppression.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        engine_mode >= 0 ==> r == engine_mode,
        engine_mode < 0 ==> r == DEFAULT_ENGINE_MODE,
))]
pub const fn restore_bubble_mode(engine_mode: i32) -> i32 {
    if engine_mode >= 0 {
        engine_mode
    } else {
        DEFAULT_ENGINE_MODE
    }
}

/// Whether a `CNWCArea::HiliteAreaObjects(on)` call dismisses the creatures' CX chat bubbles, as the engine's own
/// call with 0 zeroes their bubble decay. It runs on Tab release and whenever the keyboard goes elsewhere: a text
/// box, the options menu, quick chat, the window losing focus.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (suppressed && enabled && hilite_on == 0),
))]
pub const fn should_dismiss_bubbles_on_hilite(
    suppressed: bool,
    enabled: bool,
    hilite_on: i32,
) -> bool {
    suppressed && enabled && hilite_on == 0
}

/// Whether a box takes part in overlap separation (`PlateLayout.TakesPart`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (!fading_out && (bubble || apart)),
))]
pub const fn takes_part(fading_out: bool, bubble: bool, apart: bool) -> bool {
    !fading_out && (bubble || apart)
}

/// Whether a plate has anything to show (`PlateLayout.HasContent`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (name || band || (override_mode != 0 && para_count != 0)),
))]
pub const fn has_content(name: bool, band: bool, override_mode: i32, para_count: i32) -> bool {
    name || band || (override_mode != 0 && para_count != 0)
}

/// Whether a plate's damage-level line carries visible content and should reserve a row
/// (`PlateLayout.BandLineVisible`): `true` when `show_band` is set and either the damage caption
/// is non-empty or a visible override segment splices onto the band line (`BandFirst` / `BandLast`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (
            show_band
            && (has_band_text || ((splice == 3u8 || splice == 4u8) && splice_has_text))
        ),
))]
pub const fn band_line_visible(
    show_band: bool,
    has_band_text: bool,
    splice: u8,
    splice_has_text: bool,
) -> bool {
    show_band
        && (has_band_text
            || ((splice == 3u8 /* BandFirst */ || splice == 4u8 /* BandLast */)
                && splice_has_text))
}

/// Clamp a damage-band index into `0..BAND_COUNT`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < BAND_COUNT,
        band <= 0 ==> r == 0,
        band >= (BAND_COUNT as i32) ==> r == BAND_COUNT - 1,
        (band >= 0 && band < (BAND_COUNT as i32)) ==> r == (band as usize),
))]
pub const fn clamp_band_index(band: i32) -> usize {
    if band < 0 {
        0
    } else if band >= BAND_COUNT as i32 {
        BAND_COUNT - 1
    } else {
        band as usize
    }
}

/// Health-band RGB triplet in `0..=255` (`PlateLayout.BandColor`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        band <= 0 ==> r == (128u8, 255u8, 128u8),
        band == 1 ==> r == (200u8, 255u8, 1u8),
        band == 2 ==> r == (255u8, 200u8, 1u8),
        band == 3 ==> r == (255u8, 100u8, 1u8),
        band == 4 ==> r == (255u8, 80u8, 64u8),
        band >= 5 ==> r == (128u8, 128u8, 128u8),
))]
pub const fn band_color_rgb_u8(band: i32) -> (u8, u8, u8) {
    let idx = clamp_band_index(band);
    if idx == 0 {
        (128, 255, 128)
    } else if idx == 1 {
        (200, 255, 1)
    } else if idx == 2 {
        (255, 200, 1)
    } else if idx == 3 {
        (255, 100, 1)
    } else if idx == 4 {
        (255, 80, 64)
    } else {
        (128, 128, 128)
    }
}

/// Reaction name colour in `0..=255` (`PlateLayout.ReactionColor`): 1 friend, 2 enemy, else neutral.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        reaction == 1 ==> r == (128u8, 255u8, 128u8),
        reaction == 2 ==> r == (255u8, 80u8, 64u8),
        (reaction != 1 && reaction != 2) ==> r == (128u8, 128u8, 255u8),
))]
pub const fn reaction_color_rgb_u8(reaction: u8) -> (u8, u8, u8) {
    if reaction == 1 {
        (128, 255, 128)
    } else if reaction == 2 {
        (255, 80, 64)
    } else {
        (128, 128, 255)
    }
}

/// Speech card header/portrait selection (`PlateLayout.CardParts`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r.name != 0) <==> (!stacked && (speaker & SPEAKER_NAME) != 0 && has_name),
        (r.portrait != 0) <==> (!(stacked && plate_portrait) && (speaker & SPEAKER_PORTRAIT) != 0 && has_portrait),
        (r.is_card != 0) <==> (r.name != 0 || r.portrait != 0),
        r.name <= 1 && r.portrait <= 1 && r.is_card <= 1,
))]
pub const fn card_parts(
    speaker: i32,
    stacked: bool,
    plate_portrait: bool,
    has_name: bool,
    has_portrait: bool,
) -> CardPartsResult {
    let name = !stacked && (speaker & SPEAKER_NAME) != 0 && has_name;
    let portrait = !(stacked && plate_portrait) && (speaker & SPEAKER_PORTRAIT) != 0 && has_portrait;
    let is_card = name || portrait;
    CardPartsResult {
        is_card: if is_card { 1 } else { 0 },
        name: if name { 1 } else { 0 },
        portrait: if portrait { 1 } else { 0 },
        _pad: 0,
    }
}

/// Mode-to-placement rule for `ObjectTextBubbleOverride` (`PlateLayout.PlaceOverride`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.pre_from >= 0,
        r.pre_from <= r.pre_to,
        r.post_from >= 0,
        r.post_from <= r.post_to,
        para_count >= 1 ==> (r.pre_to <= para_count && r.post_to <= para_count),
        (mode < 1 || mode > 3 || para_count < 1) ==> (
            r.splice == 0 && r.show_name == 1 && (r.show_band != 0) == band && r.splice_idx == -1
            && r.pre_from == 0 && r.pre_to == 0 && r.post_from == 0 && r.post_to == 0
        ),
        (mode == 1 && para_count >= 1) ==> (
            r.splice == 0 && r.show_name == 0 && r.show_band == 0 && r.splice_idx == -1
            && r.pre_from == 0 && r.pre_to == para_count && r.post_from == 0 && r.post_to == 0
        ),
        (mode == 2 && para_count >= 1 && name_lines > 0) ==> (
            r.splice == 1 && r.splice_idx == para_count - 1 && r.pre_from == 0 && r.pre_to == para_count - 1
        ),
        (mode == 3 && para_count >= 1 && band) ==> (
            r.splice == 4 && r.splice_idx == 0 && r.post_from == 1 && r.post_to == para_count
        ),
))]
pub const fn place_override(
    mode: i32,
    para_count: i32,
    name_lines: i32,
    band: bool,
) -> OverridePlacement {
    let show_band_u8 = if band { 1 } else { 0 };
    if mode < 1 || mode > 3 || para_count < 1 {
        return OverridePlacement {
            splice: 0,
            show_name: 1,
            show_band: show_band_u8,
            _pad: 0,
            splice_idx: -1,
            pre_from: 0,
            pre_to: 0,
            post_from: 0,
            post_to: 0,
        };
    }

    if mode == 1 {
        return OverridePlacement {
            splice: 0,
            show_name: 0,
            show_band: 0,
            _pad: 0,
            splice_idx: -1,
            pre_from: 0,
            pre_to: para_count,
            post_from: 0,
            post_to: 0,
        };
    }

    if mode == 2 {
        let t: u8 = if name_lines > 0 {
            1 // NameFirst
        } else if band {
            3 // BandFirst
        } else {
            0 // None
        };
        if t == 0 {
            return OverridePlacement {
                splice: 0,
                show_name: 1,
                show_band: show_band_u8,
                _pad: 0,
                splice_idx: -1,
                pre_from: 0,
                pre_to: para_count,
                post_from: 0,
                post_to: 0,
            };
        }
        return OverridePlacement {
            splice: t,
            show_name: 1,
            show_band: show_band_u8,
            _pad: 0,
            splice_idx: para_count - 1,
            pre_from: 0,
            pre_to: para_count - 1,
            post_from: 0,
            post_to: 0,
        };
    }

    // mode == 3 (append)
    let a: u8 = if band {
        4 // BandLast
    } else if name_lines > 0 {
        2 // NameLast
    } else {
        0 // None
    };
    if a == 0 {
        return OverridePlacement {
            splice: 0,
            show_name: 1,
            show_band: show_band_u8,
            _pad: 0,
            splice_idx: -1,
            pre_from: 0,
            pre_to: 0,
            post_from: 0,
            post_to: para_count,
        };
    }
    OverridePlacement {
        splice: a,
        show_name: 1,
        show_band: show_band_u8,
        _pad: 0,
        splice_idx: 0,
        pre_from: 0,
        pre_to: 0,
        post_from: 1,
        post_to: para_count,
    }
}

/// Find where plate `span`'s portraits end in the portrait queue (`PlateLayout.PortraitEnd`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        count <= plate_of.len(),
        from <= count,
    ensures
        from <= r && r <= count,
        forall|k: int| (from as int) <= k < (r as int) ==> plate_of@[k] <= span,
        r < count ==> plate_of@[r as int] > span,
))]
pub fn portrait_end(plate_of: &[i32], count: usize, from: usize, span: i32) -> usize {
    let mut i = from;
    while i < count && plate_of[i] <= span {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                from <= i && i <= count,
                count <= plate_of@.len(),
                forall|k: int| (from as int) <= k < (i as int) ==> plate_of@[k] <= span,
            ]);
            verus_builtin::decreases(count - i);
        });
        i += 1;
    }
    i
}

/// Total-order comparator for recency stacking (`PlateLayout.SortsAfter`):
/// `true` when `(ap, aid)` belongs behind `(bp, bid)` (older, or same instant with larger id).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (ap < bp || (ap == bp && aid > bid)),
))]
pub const fn sorts_after(ap: i64, aid: u32, bp: i64, bid: u32) -> bool {
    ap < bp || (ap == bp && aid > bid)
}

/// Fill `order` with included indices sorted newest-first with deterministic ascending-id tie-break
/// (`PlateLayout.OrderByRecency`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    requires
        count <= old(order).len(),
        count <= posted_ms.len(),
        count <= ids.len(),
        count <= include.len(),
        count <= i32::MAX as usize,
    ensures
        n <= count,
        forall|k: int| 0 <= k < (n as int) ==> (0 <= final(order)@[k] && (final(order)@[k] as usize) < count),
))]
pub fn order_by_recency(
    order: &mut [i32],
    posted_ms: &[i64],
    ids: &[u32],
    include: &[u8],
    count: usize,
) -> usize {
    let mut n: usize = 0;
    let mut i: usize = 0;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= count,
                n <= i,
                count <= order@.len(),
                count <= posted_ms@.len(),
                count <= ids@.len(),
                count <= include@.len(),
                count <= i32::MAX as usize,
                forall|k: int| 0 <= k < (n as int) ==> (0 <= order@[k] && (order@[k] as usize) < count),
            ]);
            verus_builtin::decreases(count - i);
        });
        if include[i] != 0 {
            order[n] = i as i32;
            n += 1;
        }
        i += 1;
    }

    if n > 1 {
        let mut idx: usize = 1;
        while idx < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= idx && idx <= n,
                    n <= count,
                    count <= order@.len(),
                    count <= posted_ms@.len(),
                    count <= ids@.len(),
                    forall|k: int| 0 <= k < (n as int) ==> (0 <= order@[k] && (order@[k] as usize) < count),
                ]);
                verus_builtin::decreases(n - idx);
            });
            let v = order[idx];
            let v_usize = v as usize;
            let kp = posted_ms[v_usize];
            let kid = ids[v_usize];
            let mut j = idx;
            while j > 0 {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        j <= idx && idx < n && n <= count,
                        count <= order@.len(),
                        count <= posted_ms@.len(),
                        count <= ids@.len(),
                        0 <= v && (v as usize) < count,
                        forall|k: int| 0 <= k < (n as int) ==> (0 <= order@[k] && (order@[k] as usize) < count),
                    ]);
                    verus_builtin::decreases(j);
                });
                let prev = order[j - 1] as usize;
                if !sorts_after(posted_ms[prev], ids[prev], kp, kid) {
                    break;
                }
                order[j] = order[j - 1];
                j -= 1;
            }
            order[j] = v;
            idx += 1;
        }
    }

    n
}

/// Length in runes of the `[speaker]: ` prefix on placeable/door chat lines (`PlateLayout.SpeakerPrefixLen`).
/// Returns `0` when no prefix exists or nothing follows it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0 || (r >= 4 && r < runes.len()),
        r > 0 ==> (runes@[0] == 91u32 && runes@[(r - 3) as int] == 93u32 && runes@[(r - 2) as int] == 58u32 && runes@[(r - 1) as int] == 32u32),
))]
pub fn speaker_prefix_len_u32(runes: &[u32]) -> usize {
    let n = runes.len();
    if n < 5 || runes[0] != b'[' as u32 {
        return 0;
    }
    let limit = n - 3;
    let mut i: usize = 1;
    while i < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i && i <= limit,
                limit == n - 3,
                n == runes@.len(),
                n >= 5,
                runes@[0] == 91u32,
            ]);
            verus_builtin::decreases(limit - i);
        });
        if runes[i] == b']' as u32 && runes[i + 1] == b':' as u32 && runes[i + 2] == b' ' as u32 {
            return i + 3;
        }
        i += 1;
    }
    0
}

/// Index LF-separated lines of a UTF-16 code-unit slice into `start`/`len` (`PlateLayout.SplitLines`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    requires
        chars.len() <= i32::MAX as usize,
        max <= old(start).len(),
        max <= old(len).len(),
    ensures
        n <= max,
        chars.len() == 0 ==> n == 0,
        max == 0 ==> n == 0,
        forall|k: int| 0 <= k < (n as int) ==> (
            final(start)@[k] >= 0
            && final(len)@[k] >= 0
            && (final(start)@[k] as int) + (final(len)@[k] as int) <= (chars@.len() as int)
        ),
))]
pub fn split_lines_u16(chars: &[u16], start: &mut [i32], len: &mut [i32], max: usize) -> usize {
    let slen = chars.len();
    if slen == 0 || max == 0 {
        return 0;
    }
    let mut n: usize = 0;
    let mut from: usize = 0;
    let mut i: usize = 0;
    while i < slen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= slen,
                from <= i,
                n <= max,
                slen == chars@.len(),
                slen <= i32::MAX as usize,
                max <= start@.len(),
                max <= len@.len(),
                forall|k: int| 0 <= k < (n as int) ==> (
                    start@[k] >= 0
                    && len@[k] >= 0
                    && (start@[k] as int) + (len@[k] as int) <= (slen as int)
                ),
            ]);
            verus_builtin::decreases(slen - i);
        });
        if chars[i] == b'\n' as u16 {
            if n < max {
                start[n] = from as i32;
                len[n] = (i - from) as i32;
                n += 1;
                from = i + 1;
                if n >= max {
                    return n;
                }
            }
        }
        i += 1;
    }
    if n < max {
        start[n] = from as i32;
        len[n] = (slen - from) as i32;
        n += 1;
    }
    n
}

/// Split an `ObjectTextBubbleOverride` UTF-16 slice on LF / CR / CRLF (`PlateLayout.SplitOverride`),
/// stripping trailing empty segments down to at least 1 segment.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    requires
        chars.len() <= i32::MAX as usize,
        max <= old(start).len(),
        max <= old(len).len(),
    ensures
        n <= max,
        chars.len() == 0 ==> n == 0,
        max == 0 ==> n == 0,
        forall|k: int| 0 <= k < (n as int) ==> (
            final(start)@[k] >= 0
            && final(len)@[k] >= 0
            && (final(start)@[k] as int) + (final(len)@[k] as int) <= (chars@.len() as int)
        ),
))]
pub fn split_override_u16(chars: &[u16], start: &mut [i32], len: &mut [i32], max: usize) -> usize {
    let slen = chars.len();
    if slen == 0 || max == 0 {
        return 0;
    }
    let mut n: usize = 0;
    let mut from: usize = 0;
    let mut i: usize = 0;
    while i < slen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= slen,
                from <= i,
                n <= max,
                slen == chars@.len(),
                slen <= i32::MAX as usize,
                max <= start@.len(),
                max <= len@.len(),
                forall|k: int| 0 <= k < (n as int) ==> (
                    start@[k] >= 0
                    && len@[k] >= 0
                    && (start@[k] as int) + (len@[k] as int) <= (slen as int)
                ),
            ]);
            verus_builtin::decreases(slen - i);
        });
        let c = chars[i];
        if c == b'\n' as u16 || c == b'\r' as u16 {
            if n < max {
                start[n] = from as i32;
                len[n] = (i - from) as i32;
                n += 1;
                if c == b'\r' as u16 && i + 1 < slen && chars[i + 1] == b'\n' as u16 {
                    i += 1;
                }
                if n >= max {
                    break;
                }
                from = i + 1;
            }
        }
        i += 1;
    }
    if n < max {
        start[n] = from as i32;
        len[n] = (slen - from) as i32;
        n += 1;
    }
    while n > 1 && len[n - 1] == 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n <= max,
                max <= start@.len(),
                max <= len@.len(),
                forall|k: int| 0 <= k < (n as int) ==> (
                    start@[k] >= 0
                    && len@[k] >= 0
                    && (start@[k] as int) + (len@[k] as int) <= (slen as int)
                ),
            ]);
            verus_builtin::decreases(n);
        });
        n -= 1;
    }
    n
}

// ---------------------------------------------------------------------------
// Float math (`#[cfg_attr(verus_keep_ghost, verifier::external)]`)
// ---------------------------------------------------------------------------

/// Vanilla bubble decay duration in seconds (`NameplateNative.Decay`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn decay(text_len: i32, per_char: f32, fixed_sec: f32) -> f32 {
    if fixed_sec > FIXED_DECAY_EPSILON {
        return fixed_sec;
    }
    let t = per_char * (text_len as f32) * DECAY_PER_CHAR;
    if t < DECAY_MIN {
        DECAY_MIN
    } else if t > DECAY_MAX {
        DECAY_MAX
    } else {
        t
    }
}

/// Convert engine GL-bottom-left bubble anchor into top-left draw-space pixels (`PlateLayout.ToDrawSpace`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn to_draw_space(
    mut ex: f32,
    mut ey: f32,
    vp_x: f32,
    vp_y: f32,
    vp_w: f32,
    vp_h: f32,
    gui_scale: f32,
    draw_w: f32,
    draw_h: f32,
) -> (f32, f32) {
    if gui_scale > 0.0
        && (gui_scale > 1.0 + GUI_SCALE_EPSILON || gui_scale < 1.0 - GUI_SCALE_EPSILON)
        && vp_w > 0.0
        && vp_h > 0.0
    {
        let cx = vp_x + vp_w * 0.5;
        let cy = vp_y + vp_h * 0.5;
        ex = cx + (ex - cx) * gui_scale;
        ey = cy + (ey - cy) * gui_scale;
    }

    let x = if vp_w > 0.0 && draw_w > 0.0 {
        (ex - vp_x) * (draw_w / vp_w)
    } else {
        ex
    };
    let y = if vp_h > 0.0 && draw_h > 0.0 {
        (vp_y + vp_h - ey) * (draw_h / vp_h)
    } else if draw_h > 0.0 {
        draw_h - ey
    } else {
        -ey
    };
    (x, y)
}

/// Linear fade step over `dt_ms` for a fade of `anim_ms` (`PlateLayout.FadeStep`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fade_step(dt_ms: i64, anim_ms: f32) -> f32 {
    if dt_ms <= 0 {
        return 0.0;
    }
    if !(anim_ms > 1.0) {
        return 1.0;
    }
    let s = (dt_ms as f32) / anim_ms;
    if s > 1.0 { 1.0 } else { s }
}

/// Step `v` at most `step` toward `target` (`PlateLayout.MoveToward`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn move_toward(v: f32, target: f32, step: f32) -> f32 {
    if v < target {
        let nv = v + step;
        if nv > target { target } else { nv }
    } else if v > target {
        let nv = v - step;
        if nv < target { target } else { nv }
    } else {
        v
    }
}

/// Exponentially ease a pixel offset toward zero (`PlateLayout.SettleOffset`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn settle_offset(mut v: f32, dt_ms: i64, anim_ms: f32) -> f32 {
    if v == 0.0 || dt_ms <= 0 {
        return v;
    }
    if !(anim_ms > 0.0) {
        return 0.0;
    }
    let mut tau = anim_ms * 0.4;
    if !(tau > MIN_TAU_MS) {
        tau = MIN_TAU_MS;
    }
    let factor = (1.0 - crate::services::sound::exp_f64(-(dt_ms as f64) / (tau as f64))) as f32;
    v -= v * factor;
    if v < SNAP_PX && v > -SNAP_PX {
        0.0
    } else {
        v
    }
}

/// Compute top-left corner of a `(w x h)` box centered above `(anchor_x, anchor_y)` clamped into `(vp_w, vp_h)`
/// (`PlateLayout.Place`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn place(
    anchor_x: f32,
    anchor_y: f32,
    w: f32,
    h: f32,
    vp_w: f32,
    vp_h: f32,
) -> (f32, f32) {
    let mut x = anchor_x - w * 0.5;
    let mut y = anchor_y - h;
    if vp_w > 0.0 {
        let max_x = vp_w - w;
        if x > max_x {
            x = max_x;
        }
        if x < 0.0 {
            x = 0.0;
        }
    }
    if vp_h > 0.0 {
        let max_y = vp_h - h;
        if y > max_y {
            y = max_y;
        }
        if y < 0.0 {
            y = 0.0;
        }
    }
    (x, y)
}

/// Whether a `(w x h)` bubble standing on `(anchor_x, anchor_y)` reaches into the viewport at all
/// (`PlateLayout.Reaches`). The engine lets a bubble slide off the edge with its speaker, so one whose anchor has
/// just left the screen is still read. A missing viewport cuts nothing.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn reaches_viewport(anchor_x: f32, anchor_y: f32, w: f32, h: f32, vp_w: f32, vp_h: f32) -> bool {
    let across = vp_w <= 0.0 || (anchor_x + w * 0.5 > 0.0 && anchor_x - w * 0.5 < vp_w);
    let down = vp_h <= 0.0 || (anchor_y > 0.0 && anchor_y - h < vp_h);
    across && down
}

/// Vertically center portrait against content column (`PlateLayout.PortraitTop`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn portrait_top(pad: f32, content_h: f32, portrait_size: f32) -> f32 {
    let slack = content_h - portrait_size;
    if slack > 0.0 {
        pad + slack * 0.5
    } else {
        pad
    }
}

/// Horizontally center one text line in a column (`PlateLayout.LineX`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn line_x(col_x: f32, text_w: f32, line_w: f32) -> f32 {
    let slack = text_w - line_w;
    if slack > 0.0 {
        col_x + slack * 0.5
    } else {
        col_x
    }
}

/// Lay out portrait, name, band, and override lines into one plate (`PlateLayout.Measure`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn measure_plate(
    name_w: f32,
    name_lines: i32,
    band_w: f32,
    portrait: bool,
    band: bool,
    line_h: f32,
    scale: f32,
    pre_lines: i32,
    post_lines: i32,
    extra_w: f32,
) -> PlateMetrics {
    measure_plate_styled(
        name_w,
        name_lines,
        band_w,
        portrait,
        band,
        line_h,
        scale,
        pre_lines,
        post_lines,
        extra_w,
        PAD_PX,
        PORTRAIT_GAP_PX,
    )
}

/// Styled variant of [`measure_plate`] allowing custom design-px padding and portrait gap.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn measure_plate_styled(
    name_w: f32,
    mut name_lines: i32,
    band_w: f32,
    portrait: bool,
    band: bool,
    line_h: f32,
    scale: f32,
    mut pre_lines: i32,
    mut post_lines: i32,
    extra_w: f32,
    pad_px: f32,
    portrait_gap_px: f32,
) -> PlateMetrics {
    let pad = (if pad_px > 0.0 { pad_px } else { 0.0 }) * scale;
    let pgap = (if portrait_gap_px > 0.0 { portrait_gap_px } else { 0.0 }) * scale;
    if pre_lines < 0 {
        pre_lines = 0;
    }
    if post_lines < 0 {
        post_lines = 0;
    }
    if name_lines < 1 && pre_lines + post_lines == 0 {
        name_lines = 1;
    }
    if name_lines < 0 {
        name_lines = 0;
    }

    let mut text_w = name_w;
    if band && band_w > text_w {
        text_w = band_w;
    }
    if extra_w > text_w {
        text_w = extra_w;
    }
    if text_w < 0.0 {
        text_w = 0.0;
    }

    let pre_h = line_h * (pre_lines as f32);
    let post_h = line_h * (post_lines as f32);
    let name_h = line_h * (name_lines as f32);
    let below = if band { line_h } else { 0.0 };
    let content_h = pre_h + name_h + below + post_h;

    let mut span_lines = if name_lines > 0 { name_lines } else { pre_lines };
    if span_lines < 1 {
        span_lines = 1;
    }
    let portrait_lines = if span_lines < PORTRAIT_MAX_LINES {
        span_lines
    } else {
        PORTRAIT_MAX_LINES
    };
    let portrait_size = if portrait {
        (portrait_lines as f32) * line_h + below
    } else {
        0.0
    };
    let portrait_w = portrait_size * PORTRAIT_ASPECT;
    let col_x = pad + if portrait { portrait_w + pgap } else { 0.0 };

    let w = col_x + text_w + pad;
    let h = content_h + pad * 2.0;

    let name_y = pad + pre_h;
    let band_y = name_y + name_h;
    let post_y = name_y + name_h + below;

    PlateMetrics {
        w,
        h,
        portrait_x: pad,
        portrait_y: portrait_top(pad, content_h, portrait_size),
        portrait_size,
        name_x: col_x,
        name_y,
        band_x: col_x,
        band_y,
        text_w,
        pre_y: pad,
        post_y,
    }
}

/// Lay out a speech card (`PlateLayout.MeasureCard`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn measure_card(
    text_w: f32,
    body_h: f32,
    name_lines: i32,
    portrait_lines: i32,
    line_h: f32,
    pad: f32,
    scale: f32,
) -> CardMetrics {
    measure_card_styled(
        text_w,
        body_h,
        name_lines,
        portrait_lines,
        line_h,
        pad,
        scale,
        PORTRAIT_GAP_PX,
        NAME_GAP_PX,
    )
}

/// Styled variant of [`measure_card`] allowing custom design-px portrait gap and name/body gap.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn measure_card_styled(
    text_w: f32,
    body_h: f32,
    name_lines: i32,
    portrait_lines: i32,
    line_h: f32,
    pad: f32,
    scale: f32,
    portrait_gap_px: f32,
    name_gap_px: f32,
) -> CardMetrics {
    let pgap = (if portrait_gap_px > 0.0 { portrait_gap_px } else { 0.0 }) * scale;
    let ngap = (if name_gap_px > 0.0 { name_gap_px } else { 0.0 }) * scale;
    let ph = if portrait_lines > 0 {
        (portrait_lines as f32) * line_h
    } else {
        0.0
    };
    let pw = ph * PORTRAIT_ASPECT;
    let col_x = pad + if ph > 0.0 { pw + pgap } else { 0.0 };
    let head_h = if name_lines > 0 {
        (name_lines as f32) * line_h + ngap
    } else {
        0.0
    };
    let mut content_h = head_h + if body_h > 0.0 { body_h } else { 0.0 };
    if ph > content_h {
        content_h = ph;
    }
    CardMetrics {
        w: col_x + if text_w > 0.0 { text_w } else { 0.0 } + pad,
        h: content_h + pad * 2.0,
        portrait_w: pw,
        portrait_h: ph,
        col_x,
        body_y: pad + head_h,
    }
}

/// Distance fade factor (`PlateLayout.DistanceFade`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn distance_fade(dist: f32, max_dist: f32, mut fade_dist: f32) -> f32 {
    if max_dist <= 0.0 {
        return 1.0;
    }
    if dist >= max_dist {
        return 0.0;
    }
    if fade_dist <= 0.0 {
        return 1.0;
    }
    if fade_dist > max_dist {
        fade_dist = max_dist;
    }
    let start = max_dist - fade_dist;
    if dist <= start {
        return 1.0;
    }
    (max_dist - dist) / fade_dist
}

/// Bubble hold + linear fade alpha (`PlateLayout.BubbleAlpha`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn bubble_alpha(now_ms: i64, posted_ms: i64, hold_sec: f32, fade_sec: f32) -> f32 {
    let age = ((now_ms - posted_ms) as f32) / 1000.0;
    if age <= hold_sec {
        return 1.0;
    }
    if fade_sec <= 0.0 || age >= hold_sec + fade_sec {
        return 0.0;
    }
    1.0 - (age - hold_sec) / fade_sec
}

/// Speech tail base and tip x coordinates (`PlateLayout.TailPoints`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tail_points(
    anchor_x: f32,
    box_x: f32,
    box_w: f32,
    mut tail_w: f32,
    mut inset: f32,
) -> (f32, f32, f32) {
    let mut avail = box_w - inset * 2.0;
    if avail < tail_w {
        inset = 0.0;
        avail = box_w;
    }
    if avail < tail_w {
        tail_w = if avail > 0.0 { avail } else { 0.0 };
    }
    let half = tail_w * 0.5;
    let mut lo = box_x + inset + half;
    let mut hi = box_x + box_w - inset - half;
    if hi < lo {
        let mid = box_x + box_w * 0.5;
        lo = mid;
        hi = mid;
    }
    let cx = if anchor_x < lo {
        lo
    } else if anchor_x > hi {
        hi
    } else {
        anchor_x
    };
    let base_l = cx - half;
    let base_r = cx + half;
    let tip_x = if anchor_x < box_x {
        box_x
    } else if anchor_x > box_x + box_w {
        box_x + box_w
    } else {
        anchor_x
    };
    (base_l, base_r, tip_x)
}

/// One-pass vertical overlap separation (`PlateLayout.Separate`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn separate(
    x: &[f32],
    y: &mut [f32],
    w: &[f32],
    h: &[f32],
    order: Option<&[i32]>,
    count: usize,
    gap: f32,
    vp_h: f32,
) {
    let box_len = x.len().min(y.len()).min(w.len()).min(h.len());
    let n = match order {
        Some(ord) => count.min(ord.len()),
        None => count.min(box_len),
    };
    for oi in 1..n {
        let i = match order {
            Some(ord) => {
                let raw = ord[oi];
                if raw < 0 || (raw as usize) >= box_len {
                    continue;
                }
                raw as usize
            }
            None => oi,
        };
        for oj in 0..oi {
            let j = match order {
                Some(ord) => {
                    let raw = ord[oj];
                    if raw < 0 || (raw as usize) >= box_len {
                        continue;
                    }
                    raw as usize
                }
                None => oj,
            };
            if x[i] + w[i] <= x[j] || x[j] + w[j] <= x[i] {
                continue;
            }
            if y[i] + h[i] <= y[j] || y[j] + h[j] <= y[i] {
                continue;
            }
            y[i] = y[j] - h[i] - gap;
        }
        if vp_h <= 0.0 {
            continue;
        }
        let max_y = vp_h - h[i];
        if y[i] > max_y {
            y[i] = max_y;
        }
        if y[i] < 0.0 {
            y[i] = 0.0;
        }
    }
}

/// Absorb separation push delta into slide residual (`PlateLayout.AbsorbPush`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn absorb_push(y_off: &mut f32, last_push: &mut f32, push: f32) {
    *y_off += *last_push - push;
    *last_push = push;
}

/// Normalized health-band colour in `0..=1` (`PlateLayout.BandColor`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn band_color(band: i32) -> (f32, f32, f32) {
    let (r, g, b) = band_color_rgb_u8(band);
    (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

/// Normalized reaction colour in `0..=1` (`PlateLayout.ReactionColor`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn reaction_color(reaction: u8) -> (f32, f32, f32) {
    let (r, g, b) = reaction_color_rgb_u8(reaction);
    (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0)
}

/// Per-channel chat bubble style (`NameplateService.StyleOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn channel_style(chat_hooked: bool, enabled: bool, channel: i32) -> ChannelStyleSpec {
    let neutral = ChannelStyleSpec {
        rgb: 0,
        alpha: 1.0,
        shear: 0.0,
    };
    if !chat_hooked || !enabled || channel < 0 {
        return neutral;
    }
    match channel {
        0x02 | 0x09 | 0x12 => ChannelStyleSpec {
            rgb: 0x00FF_D28C,
            alpha: 1.0,
            shear: 0.0,
        },
        0x03 | 0x0A | 0x13 => ChannelStyleSpec {
            rgb: 0x00A8_B0BC,
            alpha: 0.75,
            shear: 0.2,
        },
        0x04 | 0x14 => ChannelStyleSpec {
            rgb: 0x00E8_A8FF,
            alpha: 1.0,
            shear: 0.0,
        },
        0x06 | 0x16 => ChannelStyleSpec {
            rgb: 0x009C_E0A0,
            alpha: 1.0,
            shear: 0.0,
        },
        0x07 | 0x0E | 0x1E => ChannelStyleSpec {
            rgb: 0x00FF_B060,
            alpha: 1.0,
            shear: 0.0,
        },
        _ => neutral,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decay_formula_matches_engine_rules() {
        assert_eq!(decay(10, 1.0, 0.0), 4.0);
        assert_eq!(decay(1000, 1.0, 0.0), 12.0);
        let mid = decay(40, 1.0, 0.0);
        assert!(mid > 5.9 && mid < 6.1);
        assert!(decay(40, 0.75, 0.0) < mid);
        assert_eq!(decay(1000, 1.0, 30.0), 30.0);
        // 0 < fixed <= 0.15 falls through to length formula.
        assert_eq!(decay(10, 1.0, 0.1), 4.0);
        assert_eq!(decay(10, 1.0, 0.15), 4.0);
        assert_eq!(decay(10, 1.0, 0.0001), 4.0);
        assert_eq!(decay(10, 1.0, 0.16), 0.16);
        assert_eq!(decay(1000, 1.0, -1.0), 12.0);
    }

    #[test]
    fn channel_and_speaker_prefix_rules() {
        assert!(!channel_bubbles(5));
        assert!(!channel_bubbles(0x0c));
        assert!(!channel_bubbles(0x0f));
        assert!(channel_bubbles(1));
        assert!(channel_bubbles(3));
        assert!(channel_bubbles(4));
        assert!(channel_bubbles(0x0e));

        assert!(speaker_prefixed(7));
        assert!(speaker_prefixed(TYPE_PLACEABLE));
        assert!(speaker_prefixed(TYPE_DOOR));
        assert!(!speaker_prefixed(TYPE_CREATURE));
        assert!(!speaker_prefixed(TYPE_ITEM));
        assert!(!speaker_prefixed(200));
    }

    #[test]
    fn draw_gate_and_modes() {
        assert_eq!(draw_gate(true, true, false, false, false), GATE_ALL);
        assert_eq!(draw_gate(false, true, false, false, false), GATE_ALL);
        assert_eq!(draw_gate(false, false, false, false, false), GATE_HIDDEN);
        assert_eq!(draw_gate(false, true, true, false, false), GATE_HIDDEN);
        assert_eq!(draw_gate(false, true, false, true, false), GATE_HIDDEN);
        // A cutscene hides the HUD (in_game false) and keeps its chat bubbles; a menu or photo mode still wins.
        assert_eq!(draw_gate(false, true, false, false, true), GATE_BUBBLES);
        assert_eq!(draw_gate(false, true, true, false, true), GATE_HIDDEN);
        assert_eq!(draw_gate(false, true, false, true, true), GATE_HIDDEN);
        assert_eq!(draw_gate(false, false, false, false, true), GATE_HIDDEN);

        assert_eq!(effective_bubble_mode(true, 2), 0);
        assert_eq!(effective_bubble_mode(false, 2), 2);
        assert_eq!(restore_bubble_mode(-1), DEFAULT_ENGINE_MODE);
        assert_eq!(restore_bubble_mode(1), 1);
    }

    #[test]
    fn band_generation_tracker_transitions() {
        let mut g = BandGenTracker::new();
        assert!(g.is_stale());
        g.mark_synced(g.generation);
        assert!(!g.is_stale());
        g.mark_stale();
        assert!(g.is_stale());
        g.generation = i32::MAX;
        g.mark_stale();
        assert_eq!(g.generation, 0);
    }

    #[test]
    fn place_override_covers_all_modes() {
        let none = place_override(0, 2, 1, true);
        assert_eq!(none.splice, PlateSplice::None as u8);
        assert_eq!(none.show_name, 1);
        assert_eq!(none.show_band, 1);

        let rep = place_override(1, 3, 2, true);
        assert_eq!(rep.show_name, 0);
        assert_eq!(rep.show_band, 0);
        assert_eq!(rep.pre_from, 0);
        assert_eq!(rep.pre_to, 3);

        let pre = place_override(2, 2, 1, true);
        assert_eq!(pre.splice, PlateSplice::NameFirst as u8);
        assert_eq!(pre.splice_idx, 1);
        assert_eq!(pre.pre_to, 1);

        let app = place_override(3, 2, 1, true);
        assert_eq!(app.splice, PlateSplice::BandLast as u8);
        assert_eq!(app.splice_idx, 0);
        assert_eq!(app.post_from, 1);
        assert_eq!(app.post_to, 2);
    }

    #[test]
    fn recency_order_and_separation() {
        let mut order = [0i32; 4];
        let posted = [100i64, 300, 300, 50];
        let ids = [10u32, 20, 5, 1];
        let include = [1u8, 1, 1, 0];
        let n = order_by_recency(&mut order, &posted, &ids, &include, 4);
        assert_eq!(n, 3);
        assert_eq!(&order[..3], &[2, 1, 0]);

        let x = [100.0f32, 100.0, 100.0];
        let mut y = [200.0f32, 200.0, 200.0];
        let w = [80.0f32, 80.0, 80.0];
        let h = [20.0f32, 20.0, 20.0];
        separate(&x, &mut y, &w, &h, Some(&order[..3]), 3, 2.0, 720.0);
        // Box 2 (first in order) stays at 200; box 1 goes to 178; box 0 goes to 156.
        assert_eq!(y[2], 200.0);
        assert_eq!(y[1], 178.0);
        assert_eq!(y[0], 156.0);
    }

    #[test]
    fn split_lines_and_override_and_prefix() {
        let u16s: alloc::vec::Vec<u16> = "a\nb\nc".encode_utf16().collect();
        let mut st = [0i32; 4];
        let mut ln = [0i32; 4];
        let n = split_lines_u16(&u16s, &mut st, &mut ln, 4);
        assert_eq!(n, 3);
        assert_eq!(&st[..3], &[0, 2, 4]);
        assert_eq!(&ln[..3], &[1, 1, 1]);

        let ov: alloc::vec::Vec<u16> = "hi\r\n\r\n".encode_utf16().collect();
        let on = split_override_u16(&ov, &mut st, &mut ln, 4);
        assert_eq!(on, 1);
        assert_eq!(st[0], 0);
        assert_eq!(ln[0], 2);

        let runes: alloc::vec::Vec<u32> = "[Chest]: Hello".chars().map(|c| c as u32).collect();
        assert_eq!(speaker_prefix_len_u32(&runes), 9);
        let empty_after: alloc::vec::Vec<u32> = "[Chest]: ".chars().map(|c| c as u32).collect();
        assert_eq!(speaker_prefix_len_u32(&empty_after), 0);
    }

    #[test]
    fn to_draw_space_and_settle_offset() {
        let (x, y) = to_draw_space(400.0, 300.0, 0.0, 0.0, 800.0, 600.0, 1.0, 800.0, 600.0);
        assert_eq!(x, 400.0);
        assert_eq!(y, 300.0);
        // Inside 0.09 dead-band: unchanged.
        let (x2, y2) = to_draw_space(200.0, 100.0, 0.0, 0.0, 800.0, 600.0, 1.05, 800.0, 600.0);
        assert_eq!((x2, y2), (200.0, 500.0));
        // Outside dead-band: un-shrunk about viewport center.
        let (x3, _) = to_draw_space(300.0, 300.0, 0.0, 0.0, 800.0, 600.0, 2.0, 800.0, 600.0);
        assert_eq!(x3, 200.0);

        let v = settle_offset(10.0, 50, 150.0);
        assert!(v > 0.0 && v < 10.0);
        assert_eq!(settle_offset(10.0, 50, 0.0), 0.0);
        assert_eq!(settle_offset(10.0, 0, 150.0), 10.0);
    }

    #[test]
    fn a_bubble_stays_until_its_box_has_left_the_viewport() {
        // 200x80 over a 1280x800 viewport.
        let at = |x, y| reaches_viewport(x, y, 200.0, 80.0, 1280.0, 800.0);
        assert!(at(640.0, 400.0));
        assert!(at(-99.0, 400.0) && at(1379.0, 400.0));
        assert!(!at(-100.0, 400.0) && !at(1380.0, 400.0));
        assert!(at(640.0, 879.0) && !at(640.0, 880.0));
        // It stands above its anchor, so an anchor off the top leaves nothing to see.
        assert!(!at(640.0, 0.0));
        assert!(reaches_viewport(-500.0, -500.0, 200.0, 80.0, 0.0, 0.0));
    }

    #[test]
    fn hilite_off_dismisses_bubbles_only_when_suppressed_and_enabled() {
        assert!(should_dismiss_bubbles_on_hilite(true, true, 0));
        assert!(!should_dismiss_bubbles_on_hilite(true, true, 1));
        assert!(!should_dismiss_bubbles_on_hilite(true, true, -1));
        assert!(!should_dismiss_bubbles_on_hilite(false, true, 0));
        assert!(!should_dismiss_bubbles_on_hilite(true, false, 0));
    }

    #[test]
    fn band_line_visible_collapses_empty_band_without_visible_splice() {
        assert!(!band_line_visible(false, true, PlateSplice::BandLast as u8, true));
        assert!(band_line_visible(true, true, PlateSplice::None as u8, false));
        assert!(!band_line_visible(true, false, PlateSplice::None as u8, false));
        assert!(!band_line_visible(true, false, PlateSplice::NameFirst as u8, true));
        assert!(!band_line_visible(true, false, PlateSplice::NameLast as u8, true));
        assert!(!band_line_visible(true, false, PlateSplice::BandFirst as u8, false));
        assert!(!band_line_visible(true, false, PlateSplice::BandLast as u8, false));
        assert!(band_line_visible(true, false, PlateSplice::BandFirst as u8, true));
        assert!(band_line_visible(true, false, PlateSplice::BandLast as u8, true));
    }
}
