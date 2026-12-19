//! Verus-verified spellbook core: 64-bit packed spell menu ID codec, contextual target
//! relevance & dispatch classifier, memorization loadout diff planner, multi-page radial
//! state & geometry, quickcast filter & ASCII case-insensitive search, and bounded
//! deterministic serialization codecs.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SPELL_LEVELS: usize = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CLASS_SLOTS: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RADIAL_PAGES: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RADIAL_WEDGES: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LEVEL_SLOTS: usize = 255;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMPTY_SPELL: u32 = u32::MAX;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INVALID_SPELL_LEVEL: u8 = u8::MAX;

// TargetType bitmask flags
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_SELF: u16 = 0x01;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_CREATURE: u16 = 0x02;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_GROUND: u16 = 0x04;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_ITEM: u16 = 0x08;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_DOOR: u16 = 0x10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_PLACEABLE: u16 = 0x20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_TRIGGER: u16 = 0x40;

// TargetKind constants
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_KIND_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_KIND_SELF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_KIND_FRIEND: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_KIND_NEUTRAL: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_KIND_HOSTILE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_KIND_GROUND: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_KIND_ITEM: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_KIND_DOOR: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_KIND_PLACEABLE: u8 = 8;

// Relevance constants
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEVANCE_INCOMPATIBLE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEVANCE_ALLOWED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEVANCE_RECOMMENDED: u8 = 2;

// Dispatch constants
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DISPATCH_ON_TARGET: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DISPATCH_ON_SELF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DISPATCH_CURSOR: u8 = 2;

// Quickcast visibility constants
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QC_HIDDEN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QC_DIMMED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QC_NORMAL: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QC_HIGHLIGHTED: u8 = 3;

// Memorization diff op kinds
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MEM_OP_UNMEMORIZE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MEM_OP_MEMORIZE: u8 = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnpackedSpellId {
    pub spell_id: u16,
    pub class_idx: u8,
    pub domain_level: u8,
    pub meta: u8,
    pub spontaneous: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TargetClassification {
    pub relevance: u8,
    pub dispatch: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemSlot {
    pub spell_id: u32,
    pub meta: u8,
    pub is_domain: u8,
    pub readied: u8,
    pub _pad: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesiredSpell {
    pub spell_id: u32,
    pub meta: u8,
    pub is_domain: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemOp {
    pub kind: u8,
    pub slot_idx: u8,
    pub meta: u8,
    pub is_domain: u8,
    pub spell_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LoadoutEntry {
    pub level: u8,
    pub meta: u8,
    pub is_domain: u8,
    pub _pad: u8,
    pub spell_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QbSlotEntry {
    pub slot: u8,
    pub ty: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub item: u32,
    pub item2: u32,
    pub param: i32,
    pub target: u32,
    pub spell: i64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RadialSlotEntry {
    pub page: u8,
    pub wedge: u8,
    pub class_idx: u8,
    pub domain_level: u8,
    pub meta: u8,
    pub is_sla: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub spell_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct QuickcastChromeBands {
    pub meta_y0: f32,
    pub meta_y1: f32,
    pub body_y0: f32,
    pub body_y1: f32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExUnpackedSpellId(UnpackedSpellId);

    #[verifier::external_type_specification]
    pub struct ExTargetClassification(TargetClassification);

    #[verifier::external_type_specification]
    pub struct ExMemSlot(MemSlot);

    #[verifier::external_type_specification]
    pub struct ExDesiredSpell(DesiredSpell);

    #[verifier::external_type_specification]
    pub struct ExMemOp(MemOp);

    #[verifier::external_type_specification]
    pub struct ExLoadoutEntry(LoadoutEntry);

    #[verifier::external_type_specification]
    pub struct ExQbSlotEntry(QbSlotEntry);

    #[verifier::external_type_specification]
    pub struct ExRadialSlotEntry(RadialSlotEntry);

    #[verifier::external_type_specification]
    pub struct ExQuickcastChromeBands(QuickcastChromeBands);

    pub open spec fn spec_pack_spell_id(
        spell_id: u16,
        class_idx: u8,
        domain_level: u8,
        meta: u8,
        spontaneous: bool,
    ) -> u64 {
        let s = spell_id as u64;
        let d = ((domain_level & 0x0fu8) as u64) << 24u64;
        let c_lo = ((class_idx & 0x03u8) as u64) << 28u64;
        let m = ((meta & 0x3fu8) as u64) << 31u64;
        let sp = (if spontaneous { 1u64 } else { 0u64 }) << 37u64;
        let c_hi = (((class_idx >> 2u8) & 0x01u8) as u64) << 38u64;
        s | d | c_lo | m | sp | c_hi
    }

    pub open spec fn spec_unpack_spell_id(packed: u64) -> UnpackedSpellId {
        let spell_id = (packed & 0xffffu64) as u16;
        let domain_level = ((packed >> 24u64) & 0x0fu64) as u8;
        let c_lo = ((packed >> 28u64) & 0x03u64) as u8;
        let c_hi = ((packed >> 38u64) & 0x01u64) as u8;
        let class_idx = c_lo | (c_hi << 2u8);
        let meta = ((packed >> 31u64) & 0x3fu64) as u8;
        let spontaneous = ((packed >> 37u64) & 0x01u64) != 0u64;
        UnpackedSpellId {
            spell_id,
            class_idx,
            domain_level,
            meta,
            spontaneous,
        }
    }

    proof fn lemma_pack_unpack_bits(s: u64, c: u64, d: u64, m: u64, sp: u64)
        requires
            s <= 0xffffu64,
            c < 8u64,
            d < 16u64,
            m < 64u64,
            sp <= 1u64,
        ensures
            ({
                let p: u64 = s
                    | ((d & 0x0fu64) << 24u64)
                    | ((c & 0x03u64) << 28u64)
                    | ((m & 0x3fu64) << 31u64)
                    | (sp << 37u64)
                    | (((c >> 2u64) & 0x01u64) << 38u64);
                &&& (p & 0xffffu64) == s
                &&& ((p >> 24u64) & 0x0fu64) == d
                &&& (((p >> 28u64) & 0x03u64) | (((p >> 38u64) & 0x01u64) << 2u64)) == c
                &&& ((p >> 31u64) & 0x3fu64) == m
                &&& ((p >> 37u64) & 0x01u64) == sp
            }),
    {
        assert((
            (s
                | ((d & 0x0fu64) << 24u64)
                | ((c & 0x03u64) << 28u64)
                | ((m & 0x3fu64) << 31u64)
                | (sp << 37u64)
                | (((c >> 2u64) & 0x01u64) << 38u64))
            & 0xffffu64
        ) == s) by (bit_vector)
            requires
                s <= 0xffffu64,
                c < 8u64,
                d < 16u64,
                m < 64u64,
                sp <= 1u64;

        assert((
            ((s
                | ((d & 0x0fu64) << 24u64)
                | ((c & 0x03u64) << 28u64)
                | ((m & 0x3fu64) << 31u64)
                | (sp << 37u64)
                | (((c >> 2u64) & 0x01u64) << 38u64)) >> 24u64)
            & 0x0fu64
        ) == d) by (bit_vector)
            requires
                s <= 0xffffu64,
                c < 8u64,
                d < 16u64,
                m < 64u64,
                sp <= 1u64;

        assert((
            (((s
                | ((d & 0x0fu64) << 24u64)
                | ((c & 0x03u64) << 28u64)
                | ((m & 0x3fu64) << 31u64)
                | (sp << 37u64)
                | (((c >> 2u64) & 0x01u64) << 38u64)) >> 28u64) & 0x03u64)
            | ((((s
                | ((d & 0x0fu64) << 24u64)
                | ((c & 0x03u64) << 28u64)
                | ((m & 0x3fu64) << 31u64)
                | (sp << 37u64)
                | (((c >> 2u64) & 0x01u64) << 38u64)) >> 38u64) & 0x01u64) << 2u64)
        ) == c) by (bit_vector)
            requires
                s <= 0xffffu64,
                c < 8u64,
                d < 16u64,
                m < 64u64,
                sp <= 1u64;

        assert((
            ((s
                | ((d & 0x0fu64) << 24u64)
                | ((c & 0x03u64) << 28u64)
                | ((m & 0x3fu64) << 31u64)
                | (sp << 37u64)
                | (((c >> 2u64) & 0x01u64) << 38u64)) >> 31u64)
            & 0x3fu64
        ) == m) by (bit_vector)
            requires
                s <= 0xffffu64,
                c < 8u64,
                d < 16u64,
                m < 64u64,
                sp <= 1u64;

        assert((
            ((s
                | ((d & 0x0fu64) << 24u64)
                | ((c & 0x03u64) << 28u64)
                | ((m & 0x3fu64) << 31u64)
                | (sp << 37u64)
                | (((c >> 2u64) & 0x01u64) << 38u64)) >> 37u64)
            & 0x01u64
        ) == sp) by (bit_vector)
            requires
                s <= 0xffffu64,
                c < 8u64,
                d < 16u64,
                m < 64u64,
                sp <= 1u64;
    }

    /// Exact roundtrip proof for `pack_spell_id` / `unpack_spell_id`.
    pub proof fn lemma_pack_unpack_roundtrip(
        spell_id: u16,
        class_idx: u8,
        domain_level: u8,
        meta: u8,
        spontaneous: bool,
    )
        requires
            class_idx < 8,
            domain_level < 16,
            meta < 64,
        ensures
            spec_unpack_spell_id(spec_pack_spell_id(spell_id, class_idx, domain_level, meta, spontaneous))
                == (UnpackedSpellId {
                    spell_id,
                    class_idx,
                    domain_level,
                    meta,
                    spontaneous,
                }),
    {
        let s = spell_id as u64;
        let c = class_idx as u64;
        let d = domain_level as u64;
        let m = meta as u64;
        let sp = if spontaneous { 1u64 } else { 0u64 };

        assert(((domain_level & 0x0fu8) as u64) == ((domain_level as u64) & 0x0fu64)) by (bit_vector);
        assert(((class_idx & 0x03u8) as u64) == ((class_idx as u64) & 0x03u64)) by (bit_vector);
        assert((((class_idx >> 2u8) & 0x01u8) as u64) == (((class_idx as u64) >> 2u64) & 0x01u64)) by (bit_vector);
        assert(((meta & 0x3fu8) as u64) == ((meta as u64) & 0x3fu64)) by (bit_vector);

        lemma_pack_unpack_bits(s, c, d, m, sp);

        let p = spec_pack_spell_id(spell_id, class_idx, domain_level, meta, spontaneous);
        let lo = (p >> 28u64) & 0x03u64;
        let hi = (p >> 38u64) & 0x01u64;
        assert(lo <= 3u64 && hi <= 1u64) by (bit_vector)
            requires lo == ((p >> 28u64) & 0x03u64), hi == ((p >> 38u64) & 0x01u64);
        assert((((lo as u8) | ((hi as u8) << 2u8)) as u64) == (lo | (hi << 2u64))) by (bit_vector)
            requires lo <= 3u64, hi <= 1u64;
    }

    pub open spec fn spec_is_valid_single_meta(meta: u8) -> bool {
        meta == 0u8
            || meta == 0x01u8
            || meta == 0x02u8
            || meta == 0x04u8
            || meta == 0x08u8
            || meta == 0x10u8
            || meta == 0x20u8
    }

    pub open spec fn spec_single_meta_cost(
        meta: u8,
        c_emp: i8,
        c_ext: i8,
        c_max: i8,
        c_qck: i8,
        c_sil: i8,
        c_stl: i8,
    ) -> i8 {
        if meta == 0x01u8 {
            c_emp
        } else if meta == 0x02u8 {
            c_ext
        } else if meta == 0x04u8 {
            c_max
        } else if meta == 0x08u8 {
            c_qck
        } else if meta == 0x10u8 {
            c_sil
        } else if meta == 0x20u8 {
            c_stl
        } else {
            0i8
        }
    }

    pub open spec fn spec_effective_spell_level(
        base_level: u8,
        meta: u8,
        owned_mask: u8,
        allowed_mask: u8,
        c_emp: i8,
        c_ext: i8,
        c_max: i8,
        c_qck: i8,
        c_sil: i8,
        c_stl: i8,
    ) -> u8 {
        if base_level >= MAX_SPELL_LEVELS as u8 {
            INVALID_SPELL_LEVEL
        } else if meta == 0u8 {
            base_level
        } else if !spec_is_valid_single_meta(meta)
            || (owned_mask & meta) == 0u8
            || (allowed_mask & meta) == 0u8
        {
            INVALID_SPELL_LEVEL
        } else {
            let cost = spec_single_meta_cost(meta, c_emp, c_ext, c_max, c_qck, c_sil, c_stl);
            let eff = (base_level as int) + (cost as int);
            if 0 <= eff && eff < MAX_SPELL_LEVELS as int {
                eff as u8
            } else {
                INVALID_SPELL_LEVEL
            }
        }
    }

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if b'A' <= b && b <= b'Z' {
            (b + 32) as u8
        } else {
            b
        }
    }

    pub open spec fn spec_match_at_ci(hay: Seq<u8>, needle: Seq<u8>, start: int) -> bool {
        0 <= start
            && start + needle.len() <= hay.len()
            && forall|j: int| 0 <= j < needle.len() ==>
                spec_ascii_lower(hay[start + j]) == spec_ascii_lower(needle[j])
    }

    pub open spec fn spec_ascii_contains_ci(hay: Seq<u8>, needle: Seq<u8>) -> bool {
        exists|start: int| spec_match_at_ci(hay, needle, start)
    }

    pub open spec fn spec_quickcast_visibility(
        uses_left: u8,
        ready_only: bool,
        excluded: bool,
        show_excluded: bool,
        relevance: u8,
        context_mode: u8,
    ) -> u8 {
        if excluded && !show_excluded {
            QC_HIDDEN
        } else if ready_only && uses_left == 0 {
            QC_HIDDEN
        } else if context_mode == 2 && relevance == RELEVANCE_INCOMPATIBLE {
            QC_HIDDEN
        } else if excluded || uses_left == 0 || (context_mode == 1 && relevance == RELEVANCE_INCOMPATIBLE) {
            QC_DIMMED
        } else if context_mode != 0 && relevance == RELEVANCE_RECOMMENDED {
            QC_HIGHLIGHTED
        } else {
            QC_NORMAL
        }
    }

    pub open spec fn spec_quickcast_hit_takes_pointer(
        in_window: bool,
        click_through: bool,
        locked: bool,
        on_spell: bool,
        on_meta_pill: bool,
        on_visible_scrollbar: bool,
        on_unlocked_chrome: bool,
    ) -> bool {
        in_window
            && (!click_through
                || on_spell
                || on_meta_pill
                || on_visible_scrollbar
                || (!locked && on_unlocked_chrome))
    }

    pub open spec fn spec_quickcast_wheel_consumes(
        pointer_hits: bool,
        click_through: bool,
        overflows: bool,
    ) -> bool {
        pointer_hits && (overflows || !click_through)
    }

    pub open spec fn spec_quickcast_right_click_self(
        enabled: bool,
        shift: bool,
        uses_left: u8,
        target_type: u16,
        hostile: bool,
    ) -> bool {
        enabled && !shift && uses_left > 0 && (!hostile || (target_type & TARGET_SELF) != 0u16)
    }
}

// ---------------------------------------------------------------------------
// Packed 64-bit Spell Menu ID Codec
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_pack_spell_id(spell_id, class_idx, domain_level, meta, spontaneous),
))]
pub const fn pack_spell_id(
    spell_id: u16,
    class_idx: u8,
    domain_level: u8,
    meta: u8,
    spontaneous: bool,
) -> u64 {
    let s = spell_id as u64;
    let d = ((domain_level & 0x0f) as u64) << 24;
    let c_lo = ((class_idx & 0x03) as u64) << 28;
    let m = ((meta & 0x3f) as u64) << 31;
    let sp = (if spontaneous { 1u64 } else { 0u64 }) << 37;
    let c_hi = (((class_idx >> 2) & 0x01) as u64) << 38;
    s | d | c_lo | m | sp | c_hi
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_unpack_spell_id(packed),
        r.class_idx < 8,
        r.domain_level < 16,
        r.meta < 64,
))]
pub fn unpack_spell_id(packed: u64) -> UnpackedSpellId {
    let spell_id = (packed & 0xffff) as u16;
    let domain_level = ((packed >> 24) & 0x0f) as u8;
    let c_lo = ((packed >> 28) & 0x03) as u8;
    let c_hi = ((packed >> 38) & 0x01) as u8;
    let class_idx = c_lo | (c_hi << 2);
    let meta = ((packed >> 31) & 0x3f) as u8;
    let spontaneous = ((packed >> 37) & 0x01) != 0;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(((packed >> 24u64) & 0x0fu64) < 16u64) by (bit_vector);
        assert(((packed >> 31u64) & 0x3fu64) < 64u64) by (bit_vector);
        assert(((((packed >> 28u64) & 0x03u64) as u8) | ((((packed >> 38u64) & 0x01u64) as u8) << 2u8)) < 8u8)
            by (bit_vector);
    }
    UnpackedSpellId {
        spell_id,
        class_idx,
        domain_level,
        meta,
        spontaneous,
    }
}

/// Signed metamagic level adjustment for a single NWN metamagic bit (`0x01`=emp, `0x02`=ext,
/// `0x04`=max, `0x08`=qck, `0x10`=sil, `0x20`=stl), matching `CNWRules::GetMetaMagicLevelCost`
/// (returns `0` for unmodified or invalid multi-bit masks).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_single_meta_cost(meta, c_emp, c_ext, c_max, c_qck, c_sil, c_stl),
        meta == 0u8 ==> r == 0i8,
        !spec_is_valid_single_meta(meta) ==> r == 0i8,
))]
pub const fn meta_level_cost(
    meta: u8,
    c_emp: i8,
    c_ext: i8,
    c_max: i8,
    c_qck: i8,
    c_sil: i8,
    c_stl: i8,
) -> i8 {
    if meta == 0x01 {
        c_emp
    } else if meta == 0x02 {
        c_ext
    } else if meta == 0x04 {
        c_max
    } else if meta == 0x08 {
        c_qck
    } else if meta == 0x10 {
        c_sil
    } else if meta == 0x20 {
        c_stl
    } else {
        0
    }
}

/// True iff `meta` is `0` (unmodified) or one of the six single NWN metamagic bits (`0x01`..`0x20`).
/// Matches `CNWRules::GetMetaMagicLevelCost` and `CNWSCreatureStats::GetMetamagicPrerequisitesMet`,
/// which reject combined metamagic masks.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_is_valid_single_meta(meta),
))]
pub const fn is_valid_single_meta(meta: u8) -> bool {
    meta == 0
        || meta == 0x01
        || meta == 0x02
        || meta == 0x04
        || meta == 0x08
        || meta == 0x10
        || meta == 0x20
}

/// Compute the effective spell slot level (`0..=9`) for casting a `base_level` spell with `meta`,
/// enforcing NWN's single-bit metamagic rule, character feat ownership (`owned_mask`), `spells.2da`
/// allowance (`allowed_mask`), and signed live `ruleset.2da` costs (supporting positive, zero, and
/// negative level adjustments). Returns `INVALID_SPELL_LEVEL` (`0xff`) whenever the combination is
/// ineligible or falls outside `0..=9`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_effective_spell_level(
            base_level,
            meta,
            owned_mask,
            allowed_mask,
            c_emp,
            c_ext,
            c_max,
            c_qck,
            c_sil,
            c_stl,
        ),
        r < MAX_SPELL_LEVELS as u8 || r == INVALID_SPELL_LEVEL,
        r != INVALID_SPELL_LEVEL ==> (
            base_level < MAX_SPELL_LEVELS as u8 && spec_is_valid_single_meta(meta)
        ),
        (meta != 0u8 && r != INVALID_SPELL_LEVEL) ==> (
            (owned_mask & meta) != 0u8 && (allowed_mask & meta) != 0u8
        ),
        (meta == 0u8 && base_level < MAX_SPELL_LEVELS as u8) ==> r == base_level,
))]
pub const fn effective_spell_level(
    base_level: u8,
    meta: u8,
    owned_mask: u8,
    allowed_mask: u8,
    c_emp: i8,
    c_ext: i8,
    c_max: i8,
    c_qck: i8,
    c_sil: i8,
    c_stl: i8,
) -> u8 {
    if base_level >= MAX_SPELL_LEVELS as u8 {
        return INVALID_SPELL_LEVEL;
    }
    if meta == 0 {
        return base_level;
    }
    if !is_valid_single_meta(meta) || (owned_mask & meta) == 0 || (allowed_mask & meta) == 0 {
        return INVALID_SPELL_LEVEL;
    }
    let cost: i8 = meta_level_cost(meta, c_emp, c_ext, c_max, c_qck, c_sil, c_stl);
    let eff: i16 = (base_level as i16) + (cost as i16);
    if eff >= 0 && eff < MAX_SPELL_LEVELS as i16 {
        eff as u8
    } else {
        INVALID_SPELL_LEVEL
    }
}

// ---------------------------------------------------------------------------
// Contextual Target Relevance & Dispatch Engine
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.relevance <= RELEVANCE_RECOMMENDED && r.dispatch <= DISPATCH_CURSOR,
        (target_kind == TARGET_KIND_HOSTILE && !hostile_setting) ==> (
            r.relevance != RELEVANCE_RECOMMENDED && r.dispatch != DISPATCH_ON_TARGET
        ),
        ((target_kind == TARGET_KIND_SELF || target_kind == TARGET_KIND_FRIEND) && hostile_setting) ==> (
            r.relevance == RELEVANCE_INCOMPATIBLE
        ),
))]
pub const fn classify_spell_for_target(
    target_kind: u8,
    target_type: u16,
    hostile_setting: bool,
) -> TargetClassification {
    // Never recommend or allow hostile spells onto self or friendly targets.
    if (target_kind == TARGET_KIND_SELF || target_kind == TARGET_KIND_FRIEND) && hostile_setting {
        return TargetClassification {
            relevance: RELEVANCE_INCOMPATIBLE,
            dispatch: DISPATCH_CURSOR,
        };
    }

    let self_only = (target_type & !TARGET_GROUND) == TARGET_SELF || target_type == TARGET_SELF;
    if self_only {
        let relevance = if target_kind == TARGET_KIND_SELF {
            RELEVANCE_RECOMMENDED
        } else {
            RELEVANCE_ALLOWED
        };
        return TargetClassification {
            relevance,
            dispatch: DISPATCH_ON_SELF,
        };
    }

    match target_kind {
        TARGET_KIND_HOSTILE => {
            if hostile_setting && (target_type & (TARGET_CREATURE | TARGET_GROUND)) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_RECOMMENDED,
                    dispatch: DISPATCH_ON_TARGET,
                }
            } else if !hostile_setting
                && (target_type & TARGET_CREATURE) != 0
                && (target_type & TARGET_SELF) == 0
            {
                TargetClassification {
                    relevance: RELEVANCE_INCOMPATIBLE,
                    dispatch: DISPATCH_CURSOR,
                }
            } else if !hostile_setting && (target_type & TARGET_SELF) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_ALLOWED,
                    dispatch: DISPATCH_ON_SELF,
                }
            } else {
                TargetClassification {
                    relevance: RELEVANCE_INCOMPATIBLE,
                    dispatch: DISPATCH_CURSOR,
                }
            }
        }
        TARGET_KIND_FRIEND => {
            if !hostile_setting && (target_type & TARGET_CREATURE) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_RECOMMENDED,
                    dispatch: DISPATCH_ON_TARGET,
                }
            } else if hostile_setting {
                TargetClassification {
                    relevance: RELEVANCE_INCOMPATIBLE,
                    dispatch: DISPATCH_CURSOR,
                }
            } else if (target_type & TARGET_SELF) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_ALLOWED,
                    dispatch: DISPATCH_ON_SELF,
                }
            } else {
                TargetClassification {
                    relevance: RELEVANCE_INCOMPATIBLE,
                    dispatch: DISPATCH_CURSOR,
                }
            }
        }
        TARGET_KIND_SELF => {
            if !hostile_setting && (target_type & (TARGET_SELF | TARGET_CREATURE)) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_RECOMMENDED,
                    dispatch: DISPATCH_ON_SELF,
                }
            } else if hostile_setting {
                TargetClassification {
                    relevance: RELEVANCE_INCOMPATIBLE,
                    dispatch: DISPATCH_CURSOR,
                }
            } else {
                TargetClassification {
                    relevance: RELEVANCE_ALLOWED,
                    dispatch: DISPATCH_CURSOR,
                }
            }
        }
        TARGET_KIND_NEUTRAL => {
            if (target_type & (TARGET_CREATURE | TARGET_GROUND)) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_ALLOWED,
                    dispatch: DISPATCH_CURSOR,
                }
            } else if (target_type & TARGET_SELF) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_ALLOWED,
                    dispatch: DISPATCH_ON_SELF,
                }
            } else {
                TargetClassification {
                    relevance: RELEVANCE_INCOMPATIBLE,
                    dispatch: DISPATCH_CURSOR,
                }
            }
        }
        TARGET_KIND_ITEM => {
            if (target_type & TARGET_ITEM) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_RECOMMENDED,
                    dispatch: DISPATCH_ON_TARGET,
                }
            } else {
                TargetClassification {
                    relevance: RELEVANCE_INCOMPATIBLE,
                    dispatch: DISPATCH_CURSOR,
                }
            }
        }
        TARGET_KIND_DOOR => {
            if (target_type & TARGET_DOOR) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_RECOMMENDED,
                    dispatch: DISPATCH_ON_TARGET,
                }
            } else {
                TargetClassification {
                    relevance: RELEVANCE_INCOMPATIBLE,
                    dispatch: DISPATCH_CURSOR,
                }
            }
        }
        TARGET_KIND_PLACEABLE => {
            if (target_type & TARGET_PLACEABLE) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_RECOMMENDED,
                    dispatch: DISPATCH_ON_TARGET,
                }
            } else {
                TargetClassification {
                    relevance: RELEVANCE_INCOMPATIBLE,
                    dispatch: DISPATCH_CURSOR,
                }
            }
        }
        TARGET_KIND_GROUND => {
            if (target_type & TARGET_GROUND) != 0 {
                TargetClassification {
                    relevance: RELEVANCE_RECOMMENDED,
                    dispatch: DISPATCH_CURSOR,
                }
            } else {
                TargetClassification {
                    relevance: RELEVANCE_ALLOWED,
                    dispatch: DISPATCH_CURSOR,
                }
            }
        }
        _ => TargetClassification {
            relevance: RELEVANCE_ALLOWED,
            dispatch: DISPATCH_CURSOR,
        },
    }
}

// ---------------------------------------------------------------------------
// Memorization Loadout Diff Planner
// ---------------------------------------------------------------------------

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= final(out).len(),
        final(out).len() == old(out).len(),
        forall|k: int| 0 <= k < r as int ==> (
            (final(out)[k].slot_idx as usize) < current.len()
            && final(out)[k].kind <= MEM_OP_MEMORIZE
        ),
))]
pub fn plan_level_diff(current: &[MemSlot], desired: &[DesiredSpell], out: &mut [MemOp]) -> usize {
    let n = if current.len() < MAX_LEVEL_SLOTS {
        current.len()
    } else {
        MAX_LEVEL_SLOTS
    };
    let m = if desired.len() < MAX_LEVEL_SLOTS {
        desired.len()
    } else {
        MAX_LEVEL_SLOTS
    };

    let mut keep: [bool; MAX_LEVEL_SLOTS] = [false; MAX_LEVEL_SLOTS];
    let mut used: [bool; MAX_LEVEL_SLOTS] = [false; MAX_LEVEL_SLOTS];

    // Pass 1: greedily match desired spells to existing readied slots first.
    let mut j: usize = 0;
    while j < m {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= m,
                m <= desired.len(),
                m <= MAX_LEVEL_SLOTS,
                n <= current.len(),
                n <= MAX_LEVEL_SLOTS,
            ]);
            verus_builtin::decreases(m - j);
        });
        if desired[j].spell_id == EMPTY_SPELL {
            used[j] = true;
        } else {
            let mut i: usize = 0;
            while i < n {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i <= n,
                        n <= current.len(),
                        n <= MAX_LEVEL_SLOTS,
                        j < m,
                        m <= desired.len(),
                        m <= MAX_LEVEL_SLOTS,
                    ]);
                    verus_builtin::decreases(n - i);
                });
                if !keep[i]
                    && current[i].readied != 0
                    && current[i].spell_id == desired[j].spell_id
                    && current[i].meta == desired[j].meta
                    && current[i].is_domain == desired[j].is_domain
                {
                    keep[i] = true;
                    used[j] = true;
                    break;
                }
                i += 1;
            }
        }
        j += 1;
    }

    // Pass 2: match remaining desired spells to any matching slot (including expended).
    let mut j2: usize = 0;
    while j2 < m {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j2 <= m,
                m <= desired.len(),
                m <= MAX_LEVEL_SLOTS,
                n <= current.len(),
                n <= MAX_LEVEL_SLOTS,
            ]);
            verus_builtin::decreases(m - j2);
        });
        if !used[j2] {
            let mut i: usize = 0;
            while i < n {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i <= n,
                        n <= current.len(),
                        n <= MAX_LEVEL_SLOTS,
                        j2 < m,
                        m <= desired.len(),
                        m <= MAX_LEVEL_SLOTS,
                    ]);
                    verus_builtin::decreases(n - i);
                });
                if !keep[i]
                    && current[i].spell_id == desired[j2].spell_id
                    && current[i].meta == desired[j2].meta
                    && current[i].is_domain == desired[j2].is_domain
                {
                    keep[i] = true;
                    used[j2] = true;
                    break;
                }
                i += 1;
            }
        }
        j2 += 1;
    }

    #[allow(unused_variables)]
    let out_len = out.len();
    let mut count: usize = 0;

    // Pass 3: unmemorize every unkept non-empty slot.
    let mut u: usize = 0;
    while u < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                u <= n,
                n <= current.len(),
                n <= MAX_LEVEL_SLOTS,
                out.len() == out_len,
                out_len == old(out).len(),
                count <= out_len,
                forall|k: int| 0 <= k < count as int ==> (
                    (out[k].slot_idx as usize) < current.len()
                    && out[k].kind <= MEM_OP_MEMORIZE
                ),
            ]);
            verus_builtin::decreases(n - u);
        });
        if !keep[u] && current[u].spell_id != EMPTY_SPELL && count < out_len {
            out[count] = MemOp {
                kind: MEM_OP_UNMEMORIZE,
                slot_idx: u as u8,
                meta: current[u].meta,
                is_domain: current[u].is_domain,
                spell_id: current[u].spell_id,
            };
            count += 1;
        }
        u += 1;
    }

    // Pass 4: memorize every unmatched desired spell into the next free slot.
    let mut d: usize = 0;
    while d < m {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                d <= m,
                m <= desired.len(),
                m <= MAX_LEVEL_SLOTS,
                n <= current.len(),
                n <= MAX_LEVEL_SLOTS,
                out.len() == out_len,
                out_len == old(out).len(),
                count <= out_len,
                forall|k: int| 0 <= k < count as int ==> (
                    (out[k].slot_idx as usize) < current.len()
                    && out[k].kind <= MEM_OP_MEMORIZE
                ),
            ]);
            verus_builtin::decreases(m - d);
        });
        if !used[d] && count < out_len {
            let mut slot: usize = 0;
            while slot < n {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        slot <= n,
                        n <= current.len(),
                        n <= MAX_LEVEL_SLOTS,
                        d < m,
                        m <= desired.len(),
                        m <= MAX_LEVEL_SLOTS,
                        out.len() == out_len,
                        out_len == old(out).len(),
                        count <= out_len,
                        forall|k: int| 0 <= k < count as int ==> (
                            (out[k].slot_idx as usize) < current.len()
                            && out[k].kind <= MEM_OP_MEMORIZE
                        ),
                    ]);
                    verus_builtin::decreases(n - slot);
                });
                if !keep[slot] && count < out_len {
                    keep[slot] = true;
                    out[count] = MemOp {
                        kind: MEM_OP_MEMORIZE,
                        slot_idx: slot as u8,
                        meta: desired[d].meta,
                        is_domain: desired[d].is_domain,
                        spell_id: desired[d].spell_id,
                    };
                    count += 1;
                    break;
                }
                slot += 1;
            }
        }
        d += 1;
    }

    count
}

// ---------------------------------------------------------------------------
// Multi-Page Spell Radial State & Geometry
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        page_count > 0 ==> r < page_count,
        page_count == 0 ==> r == 0,
))]
pub fn radial_cycle_page(current_page: u8, page_count: u8, delta: i32) -> u8 {
    if page_count == 0 {
        return 0;
    }
    let pc = page_count as i64;
    let cur = (current_page as i64) % pc;
    let rem = (cur + (delta as i64)) % pc;
    let wrapped = if rem < 0 { rem + pc } else { rem };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= wrapped as int && (wrapped as int) < (pc as int)) by (nonlinear_arith)
            requires
                pc == page_count as i64,
                1 <= pc as int && (pc as int) <= 255,
                rem as int == ((cur as int) + (delta as int)) % (pc as int)
                    || (-(pc as int) < rem as int && (rem as int) < (pc as int)),
                wrapped as int == if rem < 0 { (rem as int) + (pc as int) } else { rem as int };
    }
    wrapped as u8
}

/// Maps `'1'..'8'` (`49..=56`) and SDLK KP_1..KP_8 (`1073741913..=1073741920`) to
/// `0..wedge_count-1`, or `-1` otherwise.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == -1 || (0 <= r && r < wedge_count as int),
))]
pub const fn radial_key_to_wedge(sdl_key: i32, wedge_count: u8) -> i32 {
    let idx: i32 = if sdl_key >= 49 && sdl_key <= 56 {
        sdl_key - 49
    } else if sdl_key >= 1_073_741_913 && sdl_key <= 1_073_741_920 {
        sdl_key - 1_073_741_913
    } else {
        return -1;
    };
    if idx < (wedge_count as i32) {
        idx
    } else {
        -1
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn atan_unit(z: f32) -> f32 {
    let z2 = z * z;
    z * (0.999_866_0
        + z2 * (-0.330_299_5 + z2 * (0.180_141_0 + z2 * (-0.085_133_0 + z2 * 0.020_835_1))))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn atan2_approx(y: f32, x: f32) -> f32 {
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let ax = if x < 0.0 { -x } else { x };
    let ay = if y < 0.0 { -y } else { y };
    let a = if ax >= ay {
        atan_unit(ay / ax)
    } else {
        core::f32::consts::FRAC_PI_2 - atan_unit(ax / ay)
    };
    if x >= 0.0 {
        if y >= 0.0 { a } else { -a }
    } else if y >= 0.0 {
        core::f32::consts::PI - a
    } else {
        a - core::f32::consts::PI
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sin_approx(theta: f32) -> f32 {
    let tau = core::f32::consts::TAU;
    let pi = core::f32::consts::PI;
    let half_pi = core::f32::consts::FRAC_PI_2;
    let mut x = theta;
    // Range-reduce to [-pi, pi]
    while x > pi {
        x -= tau;
    }
    while x < -pi {
        x += tau;
    }
    // Fold to [-pi/2, pi/2]
    if x > half_pi {
        x = pi - x;
    } else if x < -half_pi {
        x = -pi - x;
    }
    let x2 = x * x;
    let x3 = x2 * x;
    let x5 = x3 * x2;
    let x7 = x5 * x2;
    x - x3 * (1.0 / 6.0) + x5 * (1.0 / 120.0) - x7 * (1.0 / 5040.0)
}

/// Hit-test a pointer offset `(dx, dy)` in SDL y-down coordinates against a radial menu.
/// Returns `-2` (outside), `-1` (center hub `r < inner_r`), or `0..wedge_count-1` clockwise
/// from North `(0, -1)` where wedge 0 is centered at North.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn radial_hit_test(dx: f32, dy: f32, inner_r: f32, outer_r: f32, wedge_count: u8) -> i32 {
    if wedge_count == 0 || outer_r <= 0.0 || dx.is_nan() || dy.is_nan() {
        return -2;
    }
    let r_sq = dx * dx + dy * dy;
    let outer_sq = outer_r * outer_r;
    if r_sq > outer_sq {
        return -2;
    }
    if inner_r > 0.0 && r_sq < inner_r * inner_r {
        return -1;
    }
    let wc = wedge_count as f32;
    let mut angle = atan2_approx(dx, -dy) + core::f32::consts::PI / wc;
    if angle < 0.0 {
        angle += core::f32::consts::TAU;
    }
    if angle >= core::f32::consts::TAU {
        angle -= core::f32::consts::TAU;
    }
    let idx = ((angle / core::f32::consts::TAU) * wc) as i32;
    if idx < 0 {
        0
    } else if idx >= (wedge_count as i32) {
        (wedge_count as i32) - 1
    } else {
        idx
    }
}

/// Center `(x, y)` of `wedge_idx` clockwise from North `(0, -1)` at `radius` in SDL y-down coords.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn radial_wedge_center(wedge_idx: u8, wedge_count: u8, radius: f32) -> (f32, f32) {
    if wedge_count == 0 {
        return (0.0, 0.0);
    }
    let idx = (wedge_idx % wedge_count) as usize;
    if wedge_count == 8 {
        const S: f32 = core::f32::consts::FRAC_1_SQRT_2;
        const TABLE_8: [(f32, f32); 8] = [
            (0.0, -1.0),
            (S, -S),
            (1.0, 0.0),
            (S, S),
            (0.0, 1.0),
            (-S, S),
            (-1.0, 0.0),
            (-S, -S),
        ];
        let (ux, uy) = TABLE_8[idx];
        return (ux * radius, uy * radius);
    }
    let theta = (idx as f32) * core::f32::consts::TAU / (wedge_count as f32);
    let sx = sin_approx(theta);
    let cy = sin_approx(theta + core::f32::consts::FRAC_PI_2);
    (sx * radius, -cy * radius)
}

// ---------------------------------------------------------------------------
// Quickcast Filter & ASCII Case-Insensitive Search
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
))]
const fn ascii_lower_byte(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        needle.len() == 0 ==> r,
        needle.len() > haystack.len() ==> !r,
        r <==> spec_ascii_contains_ci(haystack@, needle@),
))]
pub fn ascii_contains_ci(haystack: &[u8], needle: &[u8]) -> bool {
    let hlen = haystack.len();
    let nlen = needle.len();
    if nlen == 0 {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(spec_match_at_ci(haystack@, needle@, 0));
        }
        return true;
    }
    if nlen > hlen {
        return false;
    }
    let max_start = hlen - nlen;
    let mut i: usize = 0;
    while i <= max_start {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= max_start + 1,
                hlen == haystack.len(),
                nlen == needle.len(),
                nlen > 0,
                nlen <= hlen,
                max_start == hlen - nlen,
                forall|s: int| 0 <= s < i as int ==> !spec_match_at_ci(haystack@, needle@, s),
            ]);
            verus_builtin::decreases((max_start + 1) - i);
        });
        let mut j: usize = 0;
        let mut matched = true;
        while j < nlen && matched {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    j <= nlen,
                    i <= max_start,
                    hlen == haystack.len(),
                    nlen == needle.len(),
                    max_start == hlen - nlen,
                    matched ==> forall|k: int| 0 <= k < j as int ==>
                        spec_ascii_lower(haystack@[i as int + k]) == spec_ascii_lower(needle@[k]),
                    !matched ==> !spec_match_at_ci(haystack@, needle@, i as int),
                ]);
                verus_builtin::decreases((nlen - j, if matched { 1int } else { 0int }));
            });
            if ascii_lower_byte(haystack[i + j]) != ascii_lower_byte(needle[j]) {
                matched = false;
            } else {
                j += 1;
            }
        }
        if matched {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(spec_match_at_ci(haystack@, needle@, i as int));
            }
            return true;
        }
        i += 1;
    }
    false
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= QC_HIGHLIGHTED,
        r == spec_quickcast_visibility(
            uses_left,
            ready_only,
            excluded,
            show_excluded,
            relevance,
            context_mode,
        ),
))]
pub const fn quickcast_visibility(
    uses_left: u8,
    ready_only: bool,
    excluded: bool,
    show_excluded: bool,
    relevance: u8,
    context_mode: u8,
) -> u8 {
    if excluded && !show_excluded {
        QC_HIDDEN
    } else if ready_only && uses_left == 0 {
        QC_HIDDEN
    } else if context_mode == 2 && relevance == RELEVANCE_INCOMPATIBLE {
        QC_HIDDEN
    } else if excluded
        || uses_left == 0
        || (context_mode == 1 && relevance == RELEVANCE_INCOMPATIBLE)
    {
        QC_DIMMED
    } else if context_mode != 0 && relevance == RELEVANCE_RECOMMENDED {
        QC_HIGHLIGHTED
    } else {
        QC_NORMAL
    }
}

/// Decide whether Quickcast captures a pointer at a point inside or outside its window bounds.
/// When `click_through` is enabled, empty background, padding, and level headers/gutters pass
/// through; only visible spells, metamagic pills, the visible scrollbar, and unlocked window
/// chrome (title bar / close button / resize edges) capture the pointer.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_quickcast_hit_takes_pointer(
            in_window,
            click_through,
            locked,
            on_spell,
            on_meta_pill,
            on_visible_scrollbar,
            on_unlocked_chrome,
        ),
        !in_window ==> !r,
        (in_window && !click_through) ==> r,
        (in_window && on_spell) ==> r,
        (in_window && click_through && locked && !on_spell && !on_meta_pill && !on_visible_scrollbar) ==> !r,
        (in_window && click_through && !locked && on_unlocked_chrome) ==> r,
))]
pub const fn quickcast_hit_takes_pointer(
    in_window: bool,
    click_through: bool,
    locked: bool,
    on_spell: bool,
    on_meta_pill: bool,
    on_visible_scrollbar: bool,
    on_unlocked_chrome: bool,
) -> bool {
    if !in_window {
        return false;
    }
    if !click_through {
        return true;
    }
    on_spell || on_meta_pill || on_visible_scrollbar || (!locked && on_unlocked_chrome)
}

/// Decide whether Quickcast consumes a mouse wheel event. In click-through mode, wheel events
/// pass through whenever the pointer is not over a hit target or the spell list does not overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_quickcast_wheel_consumes(pointer_hits, click_through, overflows),
        !pointer_hits ==> !r,
        (pointer_hits && overflows) ==> r,
        (pointer_hits && !click_through) ==> r,
        (click_through && !overflows) ==> !r,
))]
pub const fn quickcast_wheel_consumes(
    pointer_hits: bool,
    click_through: bool,
    overflows: bool,
) -> bool {
    pointer_hits && (overflows || !click_through)
}

/// Decide whether a right-click on a Quickcast spell casts it on the caster at once instead of opening
/// the spell's menu. Shift always asks for the menu, a spent spell has nothing to cast, and a hostile
/// spell is cast on self only when `spells.2da` lets it target the caster.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_quickcast_right_click_self(enabled, shift, uses_left, target_type, hostile),
        !enabled ==> !r,
        shift ==> !r,
        uses_left == 0 ==> !r,
        (enabled && !shift && uses_left > 0 && !hostile) ==> r,
))]
pub const fn quickcast_right_click_self(
    enabled: bool,
    shift: bool,
    uses_left: u8,
    target_type: u16,
    hostile: bool,
) -> bool {
    enabled && !shift && uses_left > 0 && (!hostile || (target_type & TARGET_SELF) != 0)
}

/// Partition Quickcast's vertical interior (`[content_top, content_bottom]`) into the optional
/// spontaneous metamagic bar and scrollable spell body. When `grow_from_bottom` is true, the
/// metamagic bar sits at the bottom directly under the anchored spells; otherwise it sits at
/// the top above the body.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn quickcast_chrome_bands(
    content_top: f32,
    content_bottom: f32,
    meta_h: f32,
    gap: f32,
    grow_from_bottom: bool,
) -> QuickcastChromeBands {
    let bottom = if content_bottom > content_top {
        content_bottom
    } else {
        content_top
    };
    if !meta_h.is_finite() || meta_h <= 0.0 {
        return QuickcastChromeBands {
            meta_y0: 0.0,
            meta_y1: 0.0,
            body_y0: content_top,
            body_y1: bottom,
        };
    }
    let g = if gap.is_finite() && gap > 0.0 { gap } else { 0.0 };
    if grow_from_bottom {
        let meta_y0 = (bottom - meta_h).max(content_top);
        let body_y1 = (meta_y0 - g).max(content_top);
        QuickcastChromeBands {
            meta_y0,
            meta_y1: bottom,
            body_y0: content_top,
            body_y1,
        }
    } else {
        let meta_y1 = content_top + meta_h;
        let body_y0 = meta_y1 + g;
        let body_y1 = bottom.max(body_y0);
        QuickcastChromeBands {
            meta_y0: content_top,
            meta_y1,
            body_y0,
            body_y1,
        }
    }
}

/// Measure total scrollable content height (including top and bottom inner padding) for
/// Quickcast's visible per-level counts (`0..MAX_SPELL_LEVELS`). Returns `0.0` when no level
/// has visible spells.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn quickcast_measure_content_height(
    level_counts: &[u32],
    compact: bool,
    avail_w: f32,
    scale: f32,
) -> f32 {
    let s = if scale.is_finite() && scale > 0.5 {
        scale
    } else {
        0.5
    };
    let inner_pad = 4.0 * s;
    let level_gap = 6.0 * s;

    let mut span_h = 0.0f32;
    let mut non_empty = 0u32;

    if compact {
        let tile_sz = 34.0 * s;
        let gap = 4.0 * s;
        let gutter_w = 22.0 * s;
        let aw = if avail_w.is_finite() { avail_w } else { tile_sz };
        let icons_avail_w = (aw - gutter_w - gap).max(tile_sz);
        let raw_cols = ((icons_avail_w + gap) / (tile_sz + gap)) as i32;
        let cols = if raw_cols < 1 { 1u32 } else { raw_cols as u32 };

        for &count in level_counts {
            if count == 0 {
                continue;
            }
            let rows = count.div_ceil(cols);
            let level_h = (rows as f32) * tile_sz + ((rows - 1) as f32) * gap;
            if non_empty > 0 {
                span_h += level_gap;
            }
            span_h += level_h;
            non_empty += 1;
        }
    } else {
        let header_h = 18.0 * s;
        let row_h = 24.0 * s;
        let row_gap = 2.0 * s;

        for &count in level_counts {
            if count == 0 {
                continue;
            }
            let level_h =
                header_h + 2.0 * s + (count as f32) * row_h + ((count - 1) as f32) * row_gap;
            if non_empty > 0 {
                span_h += level_gap;
            }
            span_h += level_h;
            non_empty += 1;
        }
    }

    if non_empty == 0 {
        0.0
    } else {
        span_h + inner_pad * 2.0
    }
}

/// Compute the starting Y coordinate for drawing Quickcast's first (highest-level) spell block.
/// When `grow_from_bottom` is true and content fits inside `body_h`, the entire spell block is
/// pushed to the bottom of the body so new spells grow upward without changing level ordering.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn quickcast_content_start_y(
    body_y0: f32,
    body_h: f32,
    inner_pad: f32,
    content_h: f32,
    display_offset: f32,
    grow_from_bottom: bool,
) -> f32 {
    if grow_from_bottom
        && content_h.is_finite()
        && body_h.is_finite()
        && content_h > 0.0
        && content_h < body_h
    {
        body_y0 + (body_h - content_h) + inner_pad
    } else {
        let off = if display_offset.is_finite() {
            display_offset
        } else {
            0.0
        };
        body_y0 + inner_pad - off
    }
}

/// Maintain the Quickcast scroll offset when content height changes or the growth direction
/// toggles. In bottom-growth mode, anchors to the bottom on reset and preserves distance from
/// the bottom across content-height changes.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn quickcast_adjust_scroll_offset(
    cur_offset: f32,
    prev_max_offset: f32,
    new_max_offset: f32,
    grow_from_bottom: bool,
    reset_anchor: bool,
) -> f32 {
    let new_max = if new_max_offset.is_finite() && new_max_offset > 0.0 {
        new_max_offset
    } else {
        0.0
    };
    if !grow_from_bottom {
        if reset_anchor {
            return 0.0;
        }
        let cur = if cur_offset.is_finite() {
            cur_offset
        } else {
            0.0
        };
        return cur.clamp(0.0, new_max);
    }
    if reset_anchor {
        return new_max;
    }
    let prev_max = if prev_max_offset.is_finite() && prev_max_offset > 0.0 {
        prev_max_offset
    } else {
        0.0
    };
    let cur = if cur_offset.is_finite() {
        cur_offset
    } else {
        0.0
    };
    let dist_from_bottom = (prev_max - cur).max(0.0);
    (new_max - dist_from_bottom).clamp(0.0, new_max)
}

// ---------------------------------------------------------------------------
// Deterministic Bounded Serialization Codecs
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= old(out).len(),
    ensures
        final(out).len() == old(out).len(),
        match r {
            Some(next) => next <= final(out).len(),
            None => true,
        },
))]
fn write_byte(b: u8, out: &mut [u8], pos: usize) -> Option<usize> {
    if pos >= out.len() {
        return None;
    }
    out[pos] = b;
    Some(pos + 1)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= old(out).len(),
    ensures
        final(out).len() == old(out).len(),
        match r {
            Some(next) => next <= final(out).len(),
            None => true,
        },
))]
fn write_u64_dec(val: u64, out: &mut [u8], pos: usize) -> Option<usize> {
    if val == 0 {
        return write_byte(b'0', out, pos);
    }
    let mut digits: [u8; 20] = [0u8; 20];
    let mut n: usize = 0;
    let mut v = val;
    while v > 0 && n < 20 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([n <= 20]);
            verus_builtin::decreases(v);
        });
        let rem = (v % 10) as u8;
        digits[n] = b'0' + rem;
        v = v / 10;
        n += 1;
    }
    #[allow(unused_variables)]
    let out_len = out.len();
    if n > out_len - pos {
        return None;
    }
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= n,
                n <= 20,
                pos + n <= out_len,
                out.len() == out_len,
                out_len == old(out).len(),
            ]);
            verus_builtin::decreases(n - k);
        });
        out[pos + k] = digits[n - 1 - k];
        k += 1;
    }
    Some(pos + n)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= old(out).len(),
    ensures
        final(out).len() == old(out).len(),
        match r {
            Some(next) => next <= final(out).len(),
            None => true,
        },
))]
fn write_i64_dec(val: i64, out: &mut [u8], pos: usize) -> Option<usize> {
    if val < 0 {
        let p1 = match write_byte(b'-', out, pos) {
            Some(p) => p,
            None => return None,
        };
        let mag: u64 = if val == i64::MIN {
            9_223_372_036_854_775_808u64
        } else {
            (-val) as u64
        };
        write_u64_dec(mag, out, p1)
    } else {
        write_u64_dec(val as u64, out, pos)
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end,
        end <= data.len(),
    ensures
        true,
))]
fn parse_u64_dec(data: &[u8], start: usize, end: usize) -> Option<u64> {
    if start >= end {
        return None;
    }
    let mut acc: u64 = 0;
    let mut i = start;
    while i < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= i && i <= end && end <= data.len()]);
            verus_builtin::decreases(end - i);
        });
        let b = data[i];
        if b < b'0' || b > b'9' {
            return None;
        }
        let digit = (b - b'0') as u64;
        if acc > (u64::MAX - digit) / 10 {
            return None;
        }
        acc = acc * 10 + digit;
        i += 1;
    }
    Some(acc)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end,
        end <= data.len(),
    ensures
        true,
))]
fn parse_i64_dec(data: &[u8], start: usize, end: usize) -> Option<i64> {
    if start >= end {
        return None;
    }
    if data[start] == b'-' {
        let mag = match parse_u64_dec(data, start + 1, end) {
            Some(v) => v,
            None => return None,
        };
        if mag == 9_223_372_036_854_775_808u64 {
            Some(i64::MIN)
        } else if mag <= 9_223_372_036_854_775_807u64 {
            Some(-(mag as i64))
        } else {
            None
        }
    } else {
        let mag = match parse_u64_dec(data, start, end) {
            Some(v) => v,
            None => return None,
        };
        if mag <= 9_223_372_036_854_775_807u64 {
            Some(mag as i64)
        } else {
            None
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end,
        end <= data.len(),
    ensures
        start <= r && r <= end,
))]
fn find_byte(data: &[u8], start: usize, end: usize, sep: u8) -> usize {
    let mut i = start;
    while i < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= i && i <= end && end <= data.len()]);
            verus_builtin::decreases(end - i);
        });
        if data[i] == sep {
            return i;
        }
        i += 1;
    }
    end
}

/// Encode memorization loadout entries as `level:spell_id:meta:is_domain` separated by `;`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= final(out).len(),
        final(out).len() == old(out).len(),
))]
pub fn encode_loadout(entries: &[LoadoutEntry], out: &mut [u8]) -> usize {
    let mut written: usize = 0;
    #[allow(unused_variables)]
    let out_len = out.len();
    let mut i: usize = 0;
    while i < entries.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= entries.len(),
                written <= out_len,
                out.len() == out_len,
                out_len == old(out).len(),
            ]);
            verus_builtin::decreases(entries.len() - i);
        });
        let e = entries[i];
        let mut p = written;
        if written > 0 {
            match write_byte(b';', out, p) {
                Some(next) => p = next,
                None => break,
            }
        }
        p = match write_u64_dec(e.level as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b':', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(e.spell_id as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b':', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(e.meta as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b':', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(e.is_domain as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        written = p;
        i += 1;
    }
    written
}

/// Decode `level:spell_id:meta:is_domain` records separated by `;`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= final(out).len(),
        final(out).len() == old(out).len(),
))]
pub fn decode_loadout(data: &[u8], out: &mut [LoadoutEntry]) -> usize {
    let n = data.len();
    #[allow(unused_variables)]
    let out_len = out.len();
    let mut pos: usize = 0;
    let mut count: usize = 0;
    while pos < n && count < out_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == data.len(),
                count <= out_len,
                out.len() == out_len,
                out_len == old(out).len(),
            ]);
            verus_builtin::decreases(n - pos);
        });
        let rec_end = find_byte(data, pos, n, b';');
        let next_pos = if rec_end < n { rec_end + 1 } else { n };

        let s1 = find_byte(data, pos, rec_end, b':');
        if s1 < rec_end {
            let s2 = find_byte(data, s1 + 1, rec_end, b':');
            if s2 < rec_end {
                let s3 = find_byte(data, s2 + 1, rec_end, b':');
                if s3 < rec_end {
                    let f0 = parse_u64_dec(data, pos, s1);
                    let f1 = parse_u64_dec(data, s1 + 1, s2);
                    let f2 = parse_u64_dec(data, s2 + 1, s3);
                    let f3 = parse_u64_dec(data, s3 + 1, rec_end);
                    if let (Some(lv), Some(sp), Some(mt), Some(dm)) = (f0, f1, f2, f3) {
                        if lv <= u8::MAX as u64
                            && sp <= u32::MAX as u64
                            && mt <= u8::MAX as u64
                            && dm <= u8::MAX as u64
                        {
                            out[count] = LoadoutEntry {
                                level: lv as u8,
                                meta: mt as u8,
                                is_domain: dm as u8,
                                _pad: 0,
                                spell_id: sp as u32,
                            };
                            count += 1;
                        }
                    }
                }
            }
        }
        pos = next_pos;
    }
    count
}

/// Encode quickbar loadout entries as `slot,ty,item,item2,param,target,spell` separated by `;`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= final(out).len(),
        final(out).len() == old(out).len(),
))]
pub fn encode_qb_loadout(slots: &[QbSlotEntry], out: &mut [u8]) -> usize {
    let mut written: usize = 0;
    #[allow(unused_variables)]
    let out_len = out.len();
    let mut i: usize = 0;
    while i < slots.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= slots.len(),
                written <= out_len,
                out.len() == out_len,
                out_len == old(out).len(),
            ]);
            verus_builtin::decreases(slots.len() - i);
        });
        let s = slots[i];
        let mut p = written;
        if written > 0 {
            match write_byte(b';', out, p) {
                Some(next) => p = next,
                None => break,
            }
        }
        p = match write_u64_dec(s.slot as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(s.ty as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(s.item as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(s.item2 as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_i64_dec(s.param as i64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(s.target as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_i64_dec(s.spell, out, p) {
            Some(next) => next,
            None => break,
        };
        written = p;
        i += 1;
    }
    written
}

/// Decode `slot,ty,item,item2,param,target,spell` records separated by `;`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= final(out).len(),
        final(out).len() == old(out).len(),
))]
pub fn decode_qb_loadout(data: &[u8], out: &mut [QbSlotEntry]) -> usize {
    let n = data.len();
    #[allow(unused_variables)]
    let out_len = out.len();
    let mut pos: usize = 0;
    let mut count: usize = 0;
    while pos < n && count < out_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == data.len(),
                count <= out_len,
                out.len() == out_len,
                out_len == old(out).len(),
            ]);
            verus_builtin::decreases(n - pos);
        });
        let rec_end = find_byte(data, pos, n, b';');
        let next_pos = if rec_end < n { rec_end + 1 } else { n };

        let c1 = find_byte(data, pos, rec_end, b',');
        if c1 < rec_end {
            let c2 = find_byte(data, c1 + 1, rec_end, b',');
            if c2 < rec_end {
                let c3 = find_byte(data, c2 + 1, rec_end, b',');
                if c3 < rec_end {
                    let c4 = find_byte(data, c3 + 1, rec_end, b',');
                    if c4 < rec_end {
                        let c5 = find_byte(data, c4 + 1, rec_end, b',');
                        if c5 < rec_end {
                            let c6 = find_byte(data, c5 + 1, rec_end, b',');
                            if c6 < rec_end {
                                let f0 = parse_u64_dec(data, pos, c1);
                                let f1 = parse_u64_dec(data, c1 + 1, c2);
                                let f2 = parse_u64_dec(data, c2 + 1, c3);
                                let f3 = parse_u64_dec(data, c3 + 1, c4);
                                let f4 = parse_i64_dec(data, c4 + 1, c5);
                                let f5 = parse_u64_dec(data, c5 + 1, c6);
                                let f6 = parse_i64_dec(data, c6 + 1, rec_end);
                                if let (
                                    Some(slot),
                                    Some(ty),
                                    Some(item),
                                    Some(item2),
                                    Some(param),
                                    Some(target),
                                    Some(spell),
                                ) = (f0, f1, f2, f3, f4, f5, f6)
                                {
                                    if slot <= u8::MAX as u64
                                        && ty <= u8::MAX as u64
                                        && item <= u32::MAX as u64
                                        && item2 <= u32::MAX as u64
                                        && param >= i32::MIN as i64
                                        && param <= i32::MAX as i64
                                        && target <= u32::MAX as u64
                                    {
                                        out[count] = QbSlotEntry {
                                            slot: slot as u8,
                                            ty: ty as u8,
                                            _pad0: 0,
                                            _pad1: 0,
                                            item: item as u32,
                                            item2: item2 as u32,
                                            param: param as i32,
                                            target: target as u32,
                                            spell,
                                        };
                                        count += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        pos = next_pos;
    }
    count
}

/// Encode radial slot entries as `page,wedge,spell_id,class_idx,domain_level,meta,is_sla` separated by `;`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= final(out).len(),
        final(out).len() == old(out).len(),
))]
pub fn encode_radial(slots: &[RadialSlotEntry], out: &mut [u8]) -> usize {
    let mut written: usize = 0;
    #[allow(unused_variables)]
    let out_len = out.len();
    let mut i: usize = 0;
    while i < slots.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= slots.len(),
                written <= out_len,
                out.len() == out_len,
                out_len == old(out).len(),
            ]);
            verus_builtin::decreases(slots.len() - i);
        });
        let s = slots[i];
        let mut p = written;
        if written > 0 {
            match write_byte(b';', out, p) {
                Some(next) => p = next,
                None => break,
            }
        }
        p = match write_u64_dec(s.page as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(s.wedge as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(s.spell_id as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(s.class_idx as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(s.domain_level as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(s.meta as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_byte(b',', out, p) {
            Some(next) => next,
            None => break,
        };
        p = match write_u64_dec(s.is_sla as u64, out, p) {
            Some(next) => next,
            None => break,
        };
        written = p;
        i += 1;
    }
    written
}

/// Decode `page,wedge,spell_id,class_idx,domain_level,meta,is_sla` records separated by `;`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= final(out).len(),
        final(out).len() == old(out).len(),
))]
pub fn decode_radial(data: &[u8], out: &mut [RadialSlotEntry]) -> usize {
    let n = data.len();
    #[allow(unused_variables)]
    let out_len = out.len();
    let mut pos: usize = 0;
    let mut count: usize = 0;
    while pos < n && count < out_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == data.len(),
                count <= out_len,
                out.len() == out_len,
                out_len == old(out).len(),
            ]);
            verus_builtin::decreases(n - pos);
        });
        let rec_end = find_byte(data, pos, n, b';');
        let next_pos = if rec_end < n { rec_end + 1 } else { n };

        let c1 = find_byte(data, pos, rec_end, b',');
        if c1 < rec_end {
            let c2 = find_byte(data, c1 + 1, rec_end, b',');
            if c2 < rec_end {
                let c3 = find_byte(data, c2 + 1, rec_end, b',');
                if c3 < rec_end {
                    let c4 = find_byte(data, c3 + 1, rec_end, b',');
                    if c4 < rec_end {
                        let c5 = find_byte(data, c4 + 1, rec_end, b',');
                        if c5 < rec_end {
                            let c6 = find_byte(data, c5 + 1, rec_end, b',');
                            if c6 < rec_end {
                                let f0 = parse_u64_dec(data, pos, c1);
                                let f1 = parse_u64_dec(data, c1 + 1, c2);
                                let f2 = parse_u64_dec(data, c2 + 1, c3);
                                let f3 = parse_u64_dec(data, c3 + 1, c4);
                                let f4 = parse_u64_dec(data, c4 + 1, c5);
                                let f5 = parse_u64_dec(data, c5 + 1, c6);
                                let f6 = parse_u64_dec(data, c6 + 1, rec_end);
                                if let (
                                    Some(page),
                                    Some(wedge),
                                    Some(spell_id),
                                    Some(class_idx),
                                    Some(domain_level),
                                    Some(meta),
                                    Some(is_sla),
                                ) = (f0, f1, f2, f3, f4, f5, f6)
                                {
                                    if page <= u8::MAX as u64
                                        && wedge <= u8::MAX as u64
                                        && spell_id <= u32::MAX as u64
                                        && class_idx <= u8::MAX as u64
                                        && domain_level <= u8::MAX as u64
                                        && meta <= u8::MAX as u64
                                        && is_sla <= u8::MAX as u64
                                    {
                                        out[count] = RadialSlotEntry {
                                            page: page as u8,
                                            wedge: wedge as u8,
                                            class_idx: class_idx as u8,
                                            domain_level: domain_level as u8,
                                            meta: meta as u8,
                                            is_sla: is_sla as u8,
                                            _pad0: 0,
                                            _pad1: 0,
                                            spell_id: spell_id as u32,
                                        };
                                        count += 1;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        pos = next_pos;
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_unpack_roundtrip_exhaustive_samples() {
        for &spell_id in &[0u16, 1, 32, 511, 4096, u16::MAX] {
            for class_idx in 0u8..8 {
                for domain_level in [0u8, 1, 9, 15] {
                    for meta in [0u8, 0x01, 0x15, 0x3f] {
                        for spontaneous in [false, true] {
                            let packed =
                                pack_spell_id(spell_id, class_idx, domain_level, meta, spontaneous);
                            let u = unpack_spell_id(packed);
                            assert_eq!(
                                u,
                                UnpackedSpellId {
                                    spell_id,
                                    class_idx,
                                    domain_level,
                                    meta,
                                    spontaneous,
                                }
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn meta_cost_single_bit_and_signed() {
        assert_eq!(meta_level_cost(0, 2, 1, 3, 4, 1, 1), 0);
        assert_eq!(meta_level_cost(0x01, 2, 1, 3, 4, 1, 1), 2);
        assert_eq!(meta_level_cost(0x08, 2, 1, 3, -1, 0, 1), -1);
        assert_eq!(meta_level_cost(0x10, 2, 1, 3, -1, 0, 1), 0);
        // Combined masks are rejected as 0 matching CNWRules::GetMetaMagicLevelCost
        assert_eq!(meta_level_cost(0x01 | 0x08, 2, 1, 3, 4, 1, 1), 0);
        assert_eq!(meta_level_cost(0x3f, 2, 1, 3, 4, 1, 1), 0);
    }

    #[test]
    fn single_meta_validation_and_effective_level() {
        for m in 0u8..=255 {
            let expected = matches!(m, 0 | 1 | 2 | 4 | 8 | 16 | 32);
            assert_eq!(is_valid_single_meta(m), expected, "meta={m}");
        }
        // Unmodified spell passes regardless of owned/allowed masks if base_level < 10
        assert_eq!(effective_spell_level(0, 0, 0, 0, 2, 1, 3, 4, 1, 1), 0);
        assert_eq!(effective_spell_level(9, 0, 0, 0, 2, 1, 3, 4, 1, 1), 9);
        assert_eq!(effective_spell_level(10, 0, 0x3f, 0x3f, 2, 1, 3, 4, 1, 1), INVALID_SPELL_LEVEL);

        // Empower (+2) and Extend (+1) on Sorcerer spells, including cantrips (base 0)
        assert_eq!(effective_spell_level(0, 0x02, 0x03, 0x3f, 2, 1, 3, 4, 1, 1), 1);
        assert_eq!(effective_spell_level(3, 0x01, 0x03, 0x3f, 2, 1, 3, 4, 1, 1), 5);
        assert_eq!(effective_spell_level(7, 0x01, 0x03, 0x3f, 2, 1, 3, 4, 1, 1), 9);
        assert_eq!(effective_spell_level(8, 0x01, 0x03, 0x3f, 2, 1, 3, 4, 1, 1), INVALID_SPELL_LEVEL);

        // Custom ruleset: 0 cost, negative cost (-1), underflow below 0, and extreme i8 bounds
        assert_eq!(effective_spell_level(9, 0x10, 0x10, 0x10, 2, 1, 3, 4, 0, 1), 9);
        assert_eq!(effective_spell_level(3, 0x01, 0x01, 0x01, -1, 1, 3, 4, 1, 1), 2);
        assert_eq!(effective_spell_level(0, 0x01, 0x01, 0x01, -1, 1, 3, 4, 1, 1), INVALID_SPELL_LEVEL);
        assert_eq!(effective_spell_level(1, 0x01, 0x01, 0x01, i8::MAX, 1, 3, 4, 1, 1), INVALID_SPELL_LEVEL);
        assert_eq!(effective_spell_level(9, 0x01, 0x01, 0x01, i8::MIN, 1, 3, 4, 1, 1), INVALID_SPELL_LEVEL);

        // Rejects multi-bit mask, unowned feat, or disallowed spell bit
        assert_eq!(effective_spell_level(2, 0x03, 0x3f, 0x3f, 2, 1, 3, 4, 1, 1), INVALID_SPELL_LEVEL);
        assert_eq!(effective_spell_level(2, 0x04, 0x03, 0x3f, 2, 1, 3, 4, 1, 1), INVALID_SPELL_LEVEL);
        assert_eq!(effective_spell_level(2, 0x01, 0x03, 0x02, 2, 1, 3, 4, 1, 1), INVALID_SPELL_LEVEL);
    }

    #[test]
    fn target_classification_safety_and_dispatch() {
        // Hostile spell on hostile creature -> recommended, on target
        let c = classify_spell_for_target(TARGET_KIND_HOSTILE, TARGET_CREATURE, true);
        assert_eq!(c.relevance, RELEVANCE_RECOMMENDED);
        assert_eq!(c.dispatch, DISPATCH_ON_TARGET);

        // Friendly buff on hostile -> never recommended or auto-targeted
        let c = classify_spell_for_target(TARGET_KIND_HOSTILE, TARGET_CREATURE, false);
        assert_eq!(c.relevance, RELEVANCE_INCOMPATIBLE);
        assert_eq!(c.dispatch, DISPATCH_CURSOR);

        // Friendly self-or-creature buff on hostile -> allowed on self
        let c =
            classify_spell_for_target(TARGET_KIND_HOSTILE, TARGET_SELF | TARGET_CREATURE, false);
        assert_eq!(c.relevance, RELEVANCE_ALLOWED);
        assert_eq!(c.dispatch, DISPATCH_ON_SELF);

        // Hostile spell on self or friend -> always incompatible
        for &tk in &[TARGET_KIND_SELF, TARGET_KIND_FRIEND] {
            for &tt in &[TARGET_SELF, TARGET_CREATURE, TARGET_GROUND, TARGET_SELF | TARGET_GROUND] {
                let c = classify_spell_for_target(tk, tt, true);
                assert_eq!(c.relevance, RELEVANCE_INCOMPATIBLE);
            }
        }

        // Self-only buff on self -> recommended, on self
        let c = classify_spell_for_target(TARGET_KIND_SELF, TARGET_SELF, false);
        assert_eq!(c.relevance, RELEVANCE_RECOMMENDED);
        assert_eq!(c.dispatch, DISPATCH_ON_SELF);

        // Item / door / placeable / ground
        assert_eq!(
            classify_spell_for_target(TARGET_KIND_ITEM, TARGET_ITEM, false),
            TargetClassification {
                relevance: RELEVANCE_RECOMMENDED,
                dispatch: DISPATCH_ON_TARGET
            }
        );
        assert_eq!(
            classify_spell_for_target(TARGET_KIND_DOOR, TARGET_CREATURE, false).relevance,
            RELEVANCE_INCOMPATIBLE
        );
        assert_eq!(
            classify_spell_for_target(TARGET_KIND_PLACEABLE, TARGET_PLACEABLE, false).relevance,
            RELEVANCE_RECOMMENDED
        );
        assert_eq!(
            classify_spell_for_target(TARGET_KIND_GROUND, TARGET_GROUND, true),
            TargetClassification {
                relevance: RELEVANCE_RECOMMENDED,
                dispatch: DISPATCH_CURSOR
            }
        );
    }

    #[test]
    fn plan_level_diff_prefers_readied_and_minimizes_ops() {
        let current = [
            MemSlot { spell_id: 10, meta: 0, is_domain: 0, readied: 0, _pad: 0 },
            MemSlot { spell_id: 10, meta: 0, is_domain: 0, readied: 1, _pad: 0 },
            MemSlot { spell_id: 20, meta: 0, is_domain: 0, readied: 1, _pad: 0 },
        ];
        let desired = [
            DesiredSpell { spell_id: 10, meta: 0, is_domain: 0, _pad0: 0, _pad1: 0 },
            DesiredSpell { spell_id: 30, meta: 1, is_domain: 0, _pad0: 0, _pad1: 0 },
        ];
        let mut ops = [MemOp::default(); 8];
        let n = plan_level_diff(&current, &desired, &mut ops);
        // Slot 1 (readied spell 10) kept; slots 0 and 2 unmemorized; spell 30 memorized into slot 0.
        assert_eq!(n, 3);
        assert_eq!(ops[0].kind, MEM_OP_UNMEMORIZE);
        assert_eq!(ops[0].slot_idx, 0);
        assert_eq!(ops[1].kind, MEM_OP_UNMEMORIZE);
        assert_eq!(ops[1].slot_idx, 2);
        assert_eq!(ops[2].kind, MEM_OP_MEMORIZE);
        assert_eq!(ops[2].slot_idx, 0);
        assert_eq!(ops[2].spell_id, 30);
        assert_eq!(ops[2].meta, 1);

        // High-slot custom modules (>32 slots per level, up to MAX_LEVEL_SLOTS = 255)
        let mut big_cur = [MemSlot { spell_id: EMPTY_SPELL, meta: 0, is_domain: 0, readied: 0, _pad: 0 }; 64];
        big_cur[40] = MemSlot { spell_id: 58, meta: 0, is_domain: 0, readied: 1, _pad: 0 };
        let big_des = [
            DesiredSpell { spell_id: 58, meta: 0, is_domain: 0, _pad0: 0, _pad1: 0 },
            DesiredSpell { spell_id: 107, meta: 0, is_domain: 0, _pad0: 0, _pad1: 0 },
        ];
        let mut big_ops = [MemOp::default(); 128];
        let bn = plan_level_diff(&big_cur, &big_des, &mut big_ops);
        assert_eq!(bn, 1);
        assert_eq!(big_ops[0].kind, MEM_OP_MEMORIZE);
        assert_eq!(big_ops[0].slot_idx, 0);
        assert_eq!(big_ops[0].spell_id, 107);
    }

    #[test]
    fn radial_navigation_and_geometry() {
        assert_eq!(radial_cycle_page(0, 0, 1), 0);
        assert_eq!(radial_cycle_page(0, 4, -1), 3);
        assert_eq!(radial_cycle_page(3, 4, 1), 0);
        assert_eq!(radial_cycle_page(1, 3, -5), 2);

        assert_eq!(radial_key_to_wedge(49, 8), 0);
        assert_eq!(radial_key_to_wedge(56, 8), 7);
        assert_eq!(radial_key_to_wedge(56, 4), -1);
        assert_eq!(radial_key_to_wedge(1_073_741_913, 8), 0);
        assert_eq!(radial_key_to_wedge(1_073_741_920, 8), 7);
        assert_eq!(radial_key_to_wedge(65, 8), -1);

        // Center hub and outside
        assert_eq!(radial_hit_test(0.0, 0.0, 20.0, 100.0, 8), -1);
        assert_eq!(radial_hit_test(150.0, 0.0, 20.0, 100.0, 8), -2);
        // Cardinal directions clockwise from North
        assert_eq!(radial_hit_test(0.0, -50.0, 20.0, 100.0, 8), 0); // North
        assert_eq!(radial_hit_test(50.0, 0.0, 20.0, 100.0, 8), 2); // East
        assert_eq!(radial_hit_test(0.0, 50.0, 20.0, 100.0, 8), 4); // South
        assert_eq!(radial_hit_test(-50.0, 0.0, 20.0, 100.0, 8), 6); // West

        // Wedge centers hit-test back to their own wedge
        for w in 0u8..8 {
            let (cx, cy) = radial_wedge_center(w, 8, 60.0);
            assert_eq!(radial_hit_test(cx, cy, 20.0, 100.0, 8), w as i32);
        }
        // Non-8 wedge count fallback
        for w in 0u8..6 {
            let (cx, cy) = radial_wedge_center(w, 6, 60.0);
            assert_eq!(radial_hit_test(cx, cy, 20.0, 100.0, 6), w as i32);
        }
    }

    #[test]
    fn search_and_quickcast_visibility() {
        assert!(ascii_contains_ci(b"Magic Missile", b""));
        assert!(ascii_contains_ci(b"Magic Missile", b"mIsSiLe"));
        assert!(!ascii_contains_ci(b"Fireball", b"FireballX"));
        assert!(!ascii_contains_ci(b"Fireball", b"ice"));

        assert_eq!(quickcast_visibility(3, false, true, false, RELEVANCE_RECOMMENDED, 1), QC_HIDDEN);
        assert_eq!(quickcast_visibility(3, false, true, true, RELEVANCE_RECOMMENDED, 1), QC_DIMMED);
        assert_eq!(quickcast_visibility(0, true, false, false, RELEVANCE_RECOMMENDED, 1), QC_HIDDEN);
        assert_eq!(quickcast_visibility(0, false, false, false, RELEVANCE_RECOMMENDED, 1), QC_DIMMED);
        assert_eq!(quickcast_visibility(2, false, false, false, RELEVANCE_INCOMPATIBLE, 2), QC_HIDDEN);
        assert_eq!(quickcast_visibility(2, false, false, false, RELEVANCE_INCOMPATIBLE, 1), QC_DIMMED);
        assert_eq!(quickcast_visibility(2, false, false, false, RELEVANCE_RECOMMENDED, 1), QC_HIGHLIGHTED);
        assert_eq!(quickcast_visibility(2, false, false, false, RELEVANCE_RECOMMENDED, 0), QC_NORMAL);
    }

    #[test]
    fn quickcast_bottom_growth_and_click_through_logic() {
        // Hit policy: outside window always false; click-through off captures whole window.
        assert!(!quickcast_hit_takes_pointer(false, false, false, true, true, true, true));
        assert!(quickcast_hit_takes_pointer(true, false, true, false, false, false, false));
        // Click-through on & locked: only spells, meta pills, and visible scrollbar capture.
        assert!(!quickcast_hit_takes_pointer(true, true, true, false, false, false, false));
        assert!(!quickcast_hit_takes_pointer(true, true, true, false, false, false, true));
        assert!(quickcast_hit_takes_pointer(true, true, true, true, false, false, false));
        assert!(quickcast_hit_takes_pointer(true, true, true, false, true, false, false));
        assert!(quickcast_hit_takes_pointer(true, true, true, false, false, true, false));
        // Click-through on & unlocked: unlocked chrome (title/close/resize) captures.
        assert!(quickcast_hit_takes_pointer(true, true, false, false, false, false, true));
        assert!(!quickcast_hit_takes_pointer(true, true, false, false, false, false, false));

        // Right-click self-cast: off, Shift and a spent spell all leave the menu; a buff casts; a hostile
        // spell casts only when it may target the caster.
        assert!(!quickcast_right_click_self(false, false, 3, TARGET_SELF, false));
        assert!(!quickcast_right_click_self(true, true, 3, TARGET_SELF, false));
        assert!(!quickcast_right_click_self(true, false, 0, TARGET_SELF, false));
        assert!(quickcast_right_click_self(true, false, 1, TARGET_CREATURE, false));
        assert!(!quickcast_right_click_self(true, false, 1, TARGET_CREATURE | TARGET_GROUND, true));
        assert!(quickcast_right_click_self(true, false, 1, TARGET_SELF | TARGET_GROUND, true));

        // Wheel policy
        assert!(!quickcast_wheel_consumes(false, false, true));
        assert!(quickcast_wheel_consumes(true, false, false));
        assert!(!quickcast_wheel_consumes(true, true, false));
        assert!(quickcast_wheel_consumes(true, true, true));

        // Chrome bands: top vs bottom metamagic bar
        let top_bands = quickcast_chrome_bands(10.0, 400.0, 20.0, 4.0, false);
        assert_eq!(top_bands.meta_y0, 10.0);
        assert_eq!(top_bands.meta_y1, 30.0);
        assert_eq!(top_bands.body_y0, 34.0);
        assert_eq!(top_bands.body_y1, 400.0);

        let bot_bands = quickcast_chrome_bands(10.0, 400.0, 20.0, 4.0, true);
        assert_eq!(bot_bands.body_y0, 10.0);
        assert_eq!(bot_bands.body_y1, 376.0);
        assert_eq!(bot_bands.meta_y0, 380.0);
        assert_eq!(bot_bands.meta_y1, 400.0);

        let no_meta = quickcast_chrome_bands(10.0, 400.0, 0.0, 4.0, true);
        assert_eq!(no_meta.meta_y0, 0.0);
        assert_eq!(no_meta.meta_y1, 0.0);
        assert_eq!(no_meta.body_y0, 10.0);
        assert_eq!(no_meta.body_y1, 400.0);

        // Content height measurement (list & compact)
        let empty = [0u32; MAX_SPELL_LEVELS];
        assert_eq!(quickcast_measure_content_height(&empty, false, 240.0, 1.0), 0.0);
        assert_eq!(quickcast_measure_content_height(&empty, true, 240.0, 1.0), 0.0);

        let mut two_levels = [0u32; MAX_SPELL_LEVELS];
        two_levels[1] = 1;
        two_levels[4] = 1;
        // List: each level = 18 + 2 + 24 = 44; two levels + 6 gap = 94; + 8 inner pads = 102
        assert_eq!(quickcast_measure_content_height(&two_levels, false, 240.0, 1.0), 102.0);
        // Compact: each level = 34; two levels + 6 gap = 74; + 8 inner pads = 82
        assert_eq!(quickcast_measure_content_height(&two_levels, true, 240.0, 1.0), 82.0);

        // Start Y: top-anchored vs bottom-anchored fitting & overflow continuity
        assert_eq!(quickcast_content_start_y(10.0, 300.0, 4.0, 102.0, 0.0, false), 14.0);
        // Bottom-anchored fitting: 10 + (300 - 102) + 4 = 212 (last item ends at 212 + 94 = 306 = 310 - 4)
        assert_eq!(quickcast_content_start_y(10.0, 300.0, 4.0, 102.0, 0.0, true), 212.0);
        // Bottom-anchored overflowing at MaxOffset (400 - 300 = 100): 10 + 4 - 100 = -86; end = -86 + 392 = 306 = 310 - 4
        assert_eq!(quickcast_content_start_y(10.0, 300.0, 4.0, 400.0, 100.0, true), -86.0);

        // Scroll offset adjustment across content growth/shrink and mode toggles
        assert_eq!(quickcast_adjust_scroll_offset(0.0, 0.0, 120.0, true, true), 120.0);
        assert_eq!(quickcast_adjust_scroll_offset(0.0, 0.0, 50.0, true, false), 50.0);
        assert_eq!(quickcast_adjust_scroll_offset(50.0, 50.0, 90.0, true, false), 90.0);
        assert_eq!(quickcast_adjust_scroll_offset(60.0, 90.0, 130.0, true, false), 100.0);
        assert_eq!(quickcast_adjust_scroll_offset(0.0, 90.0, 40.0, true, false), 0.0);
        assert_eq!(quickcast_adjust_scroll_offset(80.0, 90.0, 90.0, false, true), 0.0);
    }

    #[test]
    fn loadout_qb_and_radial_codecs_roundtrip_and_malformed() {
        let entries = [
            LoadoutEntry { level: 1, meta: 0, is_domain: 0, _pad: 0, spell_id: 32 },
            LoadoutEntry { level: 3, meta: 1, is_domain: 0, _pad: 0, spell_id: 58 },
        ];
        let mut buf = [0u8; 64];
        let n = encode_loadout(&entries, &mut buf);
        assert_eq!(&buf[..n], b"1:32:0:0;3:58:1:0");
        let mut decoded = [LoadoutEntry::default(); 4];
        let dn = decode_loadout(&buf[..n], &mut decoded);
        assert_eq!(dn, 2);
        assert_eq!(&decoded[..2], &entries);

        // Malformed records are skipped without panic
        let dn_bad = decode_loadout(b"bad;1:32:0:0;999:1:0:0;2:10:0", &mut decoded);
        assert_eq!(dn_bad, 1);
        assert_eq!(decoded[0], entries[0]);

        let qb = [
            QbSlotEntry {
                slot: 0,
                ty: 2,
                _pad0: 0,
                _pad1: 0,
                item: 100,
                item2: 0,
                param: -42,
                target: 7,
                spell: i64::MIN,
            },
            QbSlotEntry {
                slot: 11,
                ty: 1,
                _pad0: 0,
                _pad1: 0,
                item: 0,
                item2: 0,
                param: i32::MAX,
                target: 0,
                spell: 123_456_789,
            },
        ];
        let mut qbuf = [0u8; 128];
        let qn = encode_qb_loadout(&qb, &mut qbuf);
        let mut qdec = [QbSlotEntry::default(); 4];
        let qdn = decode_qb_loadout(&qbuf[..qn], &mut qdec);
        assert_eq!(qdn, 2);
        assert_eq!(&qdec[..2], &qb);

        let rad = [
            RadialSlotEntry {
                page: 0,
                wedge: 3,
                class_idx: 2,
                domain_level: 1,
                meta: 4,
                is_sla: 0,
                _pad0: 0,
                _pad1: 0,
                spell_id: 42,
            },
        ];
        let mut rbuf = [0u8; 64];
        let rn = encode_radial(&rad, &mut rbuf);
        assert_eq!(&rbuf[..rn], b"0,3,42,2,1,4,0");
        let mut rdec = [RadialSlotEntry::default(); 4];
        let rdn = decode_radial(&rbuf[..rn], &mut rdec);
        assert_eq!(rdn, 1);
        assert_eq!(rdec[0], rad[0]);
    }
}
