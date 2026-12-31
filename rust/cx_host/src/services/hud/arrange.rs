//! What the backpack sort (`cx_core::services::arrange`) orders an item by and the client does not show: the store tab
//! `baseitems.2da` puts it on, its worth, its weight, and which stacks it may be put together with.

use alloc::vec;

use cx_core::services::arrange::{KIND_COUNT, KIND_REST, SortFacts, alike};

use super::hud_panel::{cached_2da, two_da_int, two_dim_arrays};
use super::inventory::{base_items_ptr, item_ptr_for};
use crate::engine::engine_gen::fns;
use crate::engine::engine_gen::views::{CNWBaseItem, CNWCItem};

/// The base item whose weight goes by its armour class (`armor.2da`).
const BASE_ARMOR: i32 = 16;

/// The facts of each of `oids`, into `out`; the default for one the client does not have. Asks the engine for every one, so
/// it is for when a sort is planned.
pub fn item_facts(oids: &[u32], out: &mut [SortFacts]) {
    for (oid, facts) in oids.iter().zip(out) {
        let item = item_ptr_for(*oid);
        *facts = if item == 0 { SortFacts { kind: KIND_REST, ..SortFacts::default() } } else { read(CNWCItem::new(item)) };
    }
}

/// The table is looked up for every cell: the engine's cache may let it go for the next one.
fn cell(table: &[u8], row: i32, column: &[u8]) -> Option<i32> {
    two_da_int(cached_2da(&two_dim_arrays(), table)?, row, column)
}

/// The weight is the item type's times the stack, which is the server's own but for two things it does not tell the client: a
/// property that changes the weight (only those the player uses are sent), and what is in a bag.
fn read(item: CNWCItem) -> SortFacts {
    // SAFETY: a live item of the client's, on the game's thread.
    let (base, stack, value) = unsafe { (item.base_item(), item.stack_size().max(1), item.cost()) };
    let kind = cell(b"baseitems", base, b"StorePanel").and_then(|p| u8::try_from(p).ok()).filter(|k| *k < KIND_COUNT);
    let one = match base {
        // SAFETY: as above.
        BASE_ARMOR => cell(b"armor", unsafe { item.armor_value() }, b"WEIGHT"),
        _ => cell(b"baseitems", base, b"TenthLBS"),
    };

    // SAFETY: as above; the count is the engine's own for these records.
    let (props, count) = unsafe { (item.active_properties(), item.active_property_count()) };
    let count = if props.is_null() { 0 } else { count.max(0) };
    // The price of one tells apart two that differ in a property the client is not told of. The server compares how many of
    // those there are, not which, so it would put the two together.
    let mut same = vec![base as u32, unsafe { item.stolen() } as u32, value / stack as u32, count as u32];
    for i in 0..count as isize {
        // SAFETY: `i` is below the count.
        let (what, sub) = unsafe { (props.at(i).property_name(), props.at(i).sub_type()) };
        same.push((what as u32) << 16 | sub as u32);
    }
    SortFacts {
        value,
        weight: one.unwrap_or(0).saturating_mul(stack),
        alike: alike(same),
        max_stack: max_stack(base),
        kind: kind.unwrap_or(KIND_REST),
    }
}

fn max_stack(base: i32) -> i32 {
    let items = base_items_ptr();
    let Some(get) = fns::get_base_item().filter(|_| items != 0) else {
        return 1;
    };
    // SAFETY: the rules' base items, which outlive the call.
    let b = CNWBaseItem::new(unsafe { get(items, base) });
    if b.is_null() { 1 } else { unsafe { b.stacking() }.max(1) as i32 }
}
