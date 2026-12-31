//! The kind of item the backpack sort (`cx_core::services::arrange`) groups by: the store tab `baseitems.2da` puts it on.

use cx_core::services::arrange::{KIND_COUNT, KIND_REST};

use super::hud_panel::{cached_2da, two_da_int, two_dim_arrays};

/// The kind of each base item of `bases`, into `out`; [`KIND_REST`] for one the table does not know. Asks the engine for
/// every one, so it is for when a sort is planned.
pub fn base_kinds(bases: &[u32], out: &mut [u8]) {
    let table = cached_2da(&two_dim_arrays(), b"baseitems").unwrap_or(0);
    for (base, kind) in bases.iter().zip(out) {
        let panel = i32::try_from(*base).ok().and_then(|row| two_da_int(table, row, b"StorePanel"));
        *kind = panel.and_then(|p| u8::try_from(p).ok()).filter(|k| *k < KIND_COUNT).unwrap_or(KIND_REST);
    }
}
