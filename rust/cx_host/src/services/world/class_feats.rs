//! A class's feat list ends where the engine stopped filling it.
//!
//! `CNWClass::LoadFeatsTable` allocates one record per row of the class's `cls_feat_*.2da` and leaves the memory as
//! the heap had it. A row naming a feat that `feat.2da` leaves blank takes one off the record count, but its place in the
//! walk is spent too, so the walk ends one row early for every such row and as many records at the end are counted
//! without ever being written. Whatever lay there is read as feats: one that looks like "granted at this level" is
//! added at level-up, and the server refuses the character.
//!
//! The loader asks `CNWRules::GetFeat` once per row it reads and fills a record for each feat it gets back, so the
//! answers it got are the records it wrote. The count is cut to that. The rows the engine never reached stay out: the
//! server's own loader skips the same ones. Same code on Linux and Windows.

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{ClassLoadFeatsTableFn, RulesGetFeatFn};
use crate::engine::engine_gen::views::CNWClass;
use crate::runtime::service::HostContext;
use crate::services::{read_slot, require_classes, require_syms};

const CHAIN_PRIORITY: i32 = 50;
/// One feat record: the feat (u16), the class level it is granted at (u8), how it is taken (u8), then three ints.
const RECORD_BYTES: usize = 16;
/// "How it is taken" of a feat the class gives by itself.
const GRANTED: u8 = 0;

static LOAD_FEATS_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GET_FEAT_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// The feat table being loaded. The rules load on the main thread, one class at a time.
struct ClassFeatsState {
    loading: AtomicBool,
    filled: AtomicU32,
}

static STATE: ClassFeatsState = ClassFeatsState {
    loading: AtomicBool::new(false),
    filled: AtomicU32::new(0),
};

/// Chain the class feat loader and the feat lookup it makes for each row.
pub fn init(ctx: &mut HostContext<'_>) -> bool {
    if !require_syms(ctx, &[SymId::ClassLoadFeatsTable, SymId::RulesGetFeat], "ClassFeats")
        || !require_classes(ctx, &["CNWClass"], "ClassFeats")
    {
        return false;
    }
    // the lookup first: a loader hooked without it would count no record as written
    let get_feat = ctx.hooks.chain_sym(
        SymId::RulesGetFeat,
        on_get_feat as *const () as usize as isize,
        CHAIN_PRIORITY,
    );
    GET_FEAT_SLOT.store(get_feat.cast(), Ordering::Release);
    if get_feat.is_null() {
        ctx.log.always("ClassFeats: GetFeat hook chain refused -- standing down");
        return false;
    }
    let load = ctx.hooks.chain_sym(
        SymId::ClassLoadFeatsTable,
        on_load_feats_table as *const () as usize as isize,
        CHAIN_PRIORITY,
    );
    LOAD_FEATS_SLOT.store(load.cast(), Ordering::Release);
    if load.is_null() {
        ctx.log.always("ClassFeats: LoadFeatsTable hook chain refused -- standing down");
        return false;
    }
    ctx.log.info("ClassFeats: active");
    true
}

unsafe extern "C" fn on_get_feat(rules: isize, feat: u16) -> isize {
    let Some(next) = (unsafe { read_slot::<RulesGetFeatFn>(&GET_FEAT_SLOT) }) else {
        return 0;
    };
    let found = unsafe { next(rules, feat) };
    if found != 0 && STATE.loading.load(Ordering::Relaxed) {
        STATE.filled.fetch_add(1, Ordering::Relaxed);
    }
    found
}

unsafe extern "C" fn on_load_feats_table(class: isize, table: isize, rules: isize) {
    let Some(next) = (unsafe { read_slot::<ClassLoadFeatsTableFn>(&LOAD_FEATS_SLOT) }) else {
        return;
    };
    STATE.filled.store(0, Ordering::Relaxed);
    STATE.loading.store(true, Ordering::Relaxed);
    // On Windows the callee destroys the table's name, so it is not read after this.
    unsafe { next(class, table, rules) };
    STATE.loading.store(false, Ordering::Relaxed);
    if class == 0 {
        return;
    }
    let view = CNWClass::new(class);
    let counted = unsafe { view.num_feats() };
    if let Some(filled) = cut_to(counted, STATE.filled.load(Ordering::Relaxed)) {
        let feats = unsafe { view.feats() };
        unsafe { view.set_num_feats(filled) };
        for i in usize::from(filled)..usize::from(counted) {
            if feats == 0 {
                break;
            }
            let record = unsafe { core::ptr::read_unaligned((feats + (i * RECORD_BYTES) as isize) as *const [u8; 4]) };
            if let Some((feat, level)) = would_grant(record) {
                crate::runtime::log::global_info(&format!(
                    "ClassFeats: leftover memory past the list reads as feat {feat} granted at level {level} -- dropped"
                ));
            }
        }
        crate::runtime::log::global_info(&format!(
            "ClassFeats: a class counts {counted} feats and has {filled}: its table names feats that feat.2da leaves blank -- the rest is dropped"
        ));
    }
}

/// The feat a dropped record would have given and the class level it would have given it at. No class level is 0.
fn would_grant(record: [u8; 4]) -> Option<(u16, u8)> {
    let [lo, hi, level, how] = record;
    (how == GRANTED && level != 0).then(|| (u16::from_le_bytes([lo, hi]), level))
}

/// The count to write back, or None when every counted record was written.
fn cut_to(counted: u16, filled: u32) -> Option<u16> {
    u16::try_from(filled).ok().filter(|&f| f < counted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// The engine's walk over a class table, true for a row whose feat exists: the count it leaves, and the records it
    /// wrote.
    fn engine_walk(rows: &[bool]) -> (u16, u32) {
        let mut counted = rows.len();
        let (mut row, mut filled) = (0, 0);
        while row < counted {
            if rows[row] {
                filled += 1;
            } else {
                counted -= 1;
            }
            row += 1;
        }
        (counted as u16, filled)
    }

    #[test]
    fn a_table_of_known_feats_is_left_alone() {
        let (counted, filled) = engine_walk(&[true; 117]);
        assert_eq!((counted, filled), (117, 117));
        assert_eq!(cut_to(counted, filled), None);
        assert_eq!(cut_to(0, 0), None);
    }

    #[test]
    fn each_blank_feat_leaves_an_unwritten_record_that_is_cut() {
        let mut rows: Vec<bool> = alloc::vec![true; 117];
        for i in [3, 40, 41] {
            rows[i] = false;
        }
        let (counted, filled) = engine_walk(&rows);
        assert_eq!((counted, filled), (114, 111), "three records are counted and never written");
        assert_eq!(cut_to(counted, filled), Some(111));
    }

    #[test]
    fn a_leftover_record_grants_only_as_the_engine_reads_it() {
        assert_eq!(would_grant([0x58, 0x01, 2, 0]), Some((344, 2)), "Ki Strike +3 at level 2");
        assert_eq!(would_grant([0x58, 0x01, 2, 3]), None, "taken from the list, not granted");
        assert_eq!(would_grant([0; 4]), None, "cleared memory grants nothing");
    }

    #[test]
    fn a_table_of_blank_feats_only_ends_empty() {
        let (counted, filled) = engine_walk(&[false; 4]);
        assert_eq!((counted, filled), (2, 0));
        assert_eq!(cut_to(counted, filled), Some(0));
    }
}
