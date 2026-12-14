//! Vtable layout, per-OS slot validation, address-point bitmap bounds, registry conflict checks,
//! and all-or-nothing boot factory readiness.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// 3. Vtable Layout, Slot Validation, Registry & Boot Readiness (Verus-verified)
// ===========================================================================

/// True iff `table` is a valid `SeamTable` index (`0..TABLE_COUNT`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((table as usize) < TABLE_COUNT),
))]
pub const fn table_is_valid(table: u8) -> bool {
    (table as usize) < TABLE_COUNT
}

/// True iff `logical` is a valid logical slot id (`0..LOGICAL_COUNT`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (logical >= 0 && (logical as usize) < LOGICAL_COUNT),
))]
pub const fn logical_id_valid(logical: i32) -> bool {
    logical >= 0 && (logical as usize) < LOGICAL_COUNT
}

/// True iff `kind` is a valid `FacadeKind` (`0..FACADE_KIND_COUNT`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((kind as usize) < FACADE_KIND_COUNT),
))]
pub const fn facade_kind_valid(kind: u8) -> bool {
    (kind as usize) < FACADE_KIND_COUNT
}

/// Map a `FacadeKind` to its primary `SeamTable` index (`SeamLayout.PrimaryTable`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r as usize) < TABLE_COUNT,
        kind == FACADE_KIND_OBJECT ==> r == TABLE_GOB,
        kind == FACADE_KIND_STRING ==> r == TABLE_STRING_GOB,
        kind == FACADE_KIND_SCENE ==> r == TABLE_SCENE,
        kind == FACADE_KIND_CAMERA ==> r == TABLE_CAMERA,
))]
pub const fn primary_table_for_kind(kind: u8) -> u8 {
    match kind {
        FACADE_KIND_OBJECT => TABLE_GOB,
        FACADE_KIND_STRING => TABLE_STRING_GOB,
        FACADE_KIND_SCENE => TABLE_SCENE,
        _ => TABLE_CAMERA,
    }
}

/// Validate that every entry in a table's slot order is a non-negative logical id `< LOGICAL_COUNT`.
/// Returns `-1` when all slots are valid, or the first invalid index `>= 0`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        slots.len() <= i32::MAX as usize,
    ensures
        r == -1 <==> spec_slots_valid(slots@),
        r >= 0 ==> ((r as usize) < slots.len() && (slots[r as int] < 0 || (slots[r as int] as usize) >= LOGICAL_COUNT)),
))]
pub fn validate_table_slots(slots: &[i16]) -> i32 {
    let mut i: usize = 0;
    while i < slots.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= slots.len(),
                slots.len() <= i32::MAX as usize,
                forall|k: int| 0 <= k < i as int ==>
                    0i16 <= slots[k] && (slots[k] as usize) < LOGICAL_COUNT,
            ]);
            verus_builtin::decreases(slots.len() - i);
        });
        let v = slots[i];
        if v < 0 || (v as usize) >= LOGICAL_COUNT {
            return i as i32;
        }
        i += 1;
    }
    -1
}

/// Total words required for all 6 live + 6 poison vtables (each carrying a 2-word Itanium prefix).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        forall|i: int| 0 <= i < TABLE_COUNT as int ==> slot_counts@[i] <= MAX_TABLE_SLOTS,
    ensures
        r <= TABLE_COUNT * 2 * (2 + MAX_TABLE_SLOTS),
        r >= TABLE_COUNT * 4,
))]
pub fn vtable_layout_words(slot_counts: &[usize; TABLE_COUNT]) -> usize {
    let mut words: usize = 0;
    let mut i: usize = 0;
    while i < TABLE_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= TABLE_COUNT,
                forall|k: int| 0 <= k < TABLE_COUNT as int ==> slot_counts@[k] <= MAX_TABLE_SLOTS,
                words <= i * 8196,
                words >= i * 4,
            ]);
            verus_builtin::decreases(TABLE_COUNT - i);
        });
        let sc = slot_counts[i];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(sc <= MAX_TABLE_SLOTS);
            assert(2 * (2 + sc) <= 8196);
        }
        words += 2 * (2 + sc);
        i += 1;
    }
    words
}

/// Total live virtual slots across all 6 tables (fixes `Facade.Build`'s `words - 2 * tables.Length` count bug).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        forall|i: int| 0 <= i < TABLE_COUNT as int ==> slot_counts[i] <= MAX_TABLE_SLOTS,
    ensures
        r <= TABLE_COUNT * MAX_TABLE_SLOTS,
))]
pub fn vtable_live_slot_total(slot_counts: &[usize; TABLE_COUNT]) -> usize {
    let mut total: usize = 0;
    let mut i: usize = 0;
    while i < TABLE_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= TABLE_COUNT,
                forall|k: int| 0 <= k < TABLE_COUNT as int ==> slot_counts[k] <= MAX_TABLE_SLOTS,
                total <= i * MAX_TABLE_SLOTS,
            ]);
            verus_builtin::decreases(TABLE_COUNT - i);
        });
        total += slot_counts[i];
        i += 1;
    }
    total
}

/// Validate a `vptr` against the contiguous vtable block and compute its exact bitmap coordinates
/// (`Facade.Shell` / `Facade.PointBit`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        r.valid == 1 ==> (
            table_base != 0
                && table_bytes > 0
                && vptr >= table_base
                && (vptr - table_base) < table_bytes
                && ((vptr - table_base) % 8) == 0
                && (r.word_index as usize) < point_bits_len
        ),
        table_base == 0 ==> r.valid == 0,
        table_bytes == 0 ==> r.valid == 0,
        vptr < table_base ==> r.valid == 0,
))]
pub const fn point_bit_check(
    vptr: usize,
    table_base: usize,
    table_bytes: usize,
    point_bits_len: usize,
) -> PointBitCheck {
    if table_base == 0 || table_bytes == 0 || vptr < table_base {
        return PointBitCheck {
            bit_mask: 0,
            word_index: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let off = vptr - table_base;
    if off >= table_bytes || (off % 8) != 0 {
        return PointBitCheck {
            bit_mask: 0,
            word_index: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let w = off / 8;
    let word_idx = w / 64;
    let bit_idx = (w % 64) as u32;
    if word_idx >= point_bits_len || word_idx > (u32::MAX as usize) {
        return PointBitCheck {
            bit_mask: 0,
            word_index: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    PointBitCheck {
        bit_mask: 1u64 << bit_idx,
        word_index: word_idx as u32,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Validate a `SeamRegistry.Slot` registration attempt.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !spec_logical_id_valid(logical_id) ==> r == REG_ERR_BAD_SLOT,
        (spec_logical_id_valid(logical_id) && new_impl == 0) ==> r == REG_ERR_NULL_IMPL,
        (spec_logical_id_valid(logical_id) && new_impl != 0 && existing_impl != 0 && existing_impl != new_impl)
            ==> r == REG_ERR_CONFLICT,
        (spec_logical_id_valid(logical_id) && new_impl != 0 && (existing_impl == 0 || existing_impl == new_impl))
            ==> r == REG_OK,
))]
pub const fn registry_check_slot(logical_id: i32, existing_impl: usize, new_impl: usize) -> u8 {
    if !logical_id_valid(logical_id) {
        return REG_ERR_BAD_SLOT;
    }
    if new_impl == 0 {
        return REG_ERR_NULL_IMPL;
    }
    if existing_impl != 0 && existing_impl != new_impl {
        return REG_ERR_CONFLICT;
    }
    REG_OK
}

/// Validate a `SeamRegistry.ReplaceEngine` registration attempt.
/// Fixes C#'s missing null-handler and empty-symbol guards.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        symbol_len == 0 ==> r == REG_ERR_BAD_SYMBOL,
        (symbol_len > 0 && handler == 0) ==> r == REG_ERR_NULL_IMPL,
        (symbol_len > 0 && handler != 0 && already_replaced) ==> r == REG_ERR_CONFLICT,
        (symbol_len > 0 && handler != 0 && !already_replaced) ==> r == REG_OK,
))]
pub const fn registry_check_replace(
    symbol_len: usize,
    handler: usize,
    already_replaced: bool,
) -> u8 {
    if symbol_len == 0 {
        return REG_ERR_BAD_SYMBOL;
    }
    if handler == 0 {
        return REG_ERR_NULL_IMPL;
    }
    if already_replaced {
        return REG_ERR_CONFLICT;
    }
    REG_OK
}

/// All-or-nothing seam factory readiness verdict (`SeamService.Initialize`).
/// Proven by Verus: `ready == 1` iff every prerequisite (self-check, `NewCAurObject`,
/// `NewCAurString`, `NewCAurScene`/`NewCAurCamera`, and vtable build) succeeded with `missing_mask == 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ready == 0 || r.ready == 1,
        (r.ready == 1) <==> (selfcheck_ok && has_new_object && has_new_string && has_scene_hooks && vtables_built),
        (r.ready == 1) <==> (r.missing_mask == BOOT_READY && r.missing_count == 0),
        r.missing_count <= 5,
))]
pub const fn factory_readiness_verdict(
    selfcheck_ok: bool,
    has_new_object: bool,
    has_new_string: bool,
    has_scene_hooks: bool,
    vtables_built: bool,
) -> FactoryReadinessVerdict {
    let mut mask: u8 = BOOT_READY;
    let mut count: u32 = 0;
    if !has_new_object {
        mask += BOOT_MISSING_OBJECT;
        count += 1;
    }
    if !has_new_string {
        mask += BOOT_MISSING_STRING;
        count += 1;
    }
    if !has_scene_hooks {
        mask += BOOT_MISSING_SCENE;
        count += 1;
    }
    if !selfcheck_ok {
        mask += BOOT_SELFCHECK_FAILED;
        count += 1;
    }
    if !vtables_built {
        mask += BOOT_VTABLES_FAILED;
        count += 1;
    }
    FactoryReadinessVerdict {
        missing_count: count,
        ready: if count == 0 { 1 } else { 0 },
        missing_mask: mask,
        _pad0: 0,
        _pad1: 0,
    }
}
