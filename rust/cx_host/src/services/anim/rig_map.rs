//! 2DA skeleton bone-name & appearance head resolver (`managed/Services/Anim/RigMap.cs`).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, AtomicU8, AtomicU64, Ordering};

use cx_core::anim::upper::{BONE_COUNT, ascii_lower, rig_key_bytes};

use crate::engine::builds;
use crate::engine::engine_gen::views::{C2DA, CNWCCreature, CNWRules, CTwoDimArrays, Gob, Model};
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::runtime::game_gate;
use crate::runtime::log;
use crate::platform::native::{OwnedExoString, destroy_exo_string, read_exo_bytes};
use crate::services::{read_trampoline, store_opt_fn};
use crate::engine::symbols::resolve_sym;
use crate::platform::sync::SpinMutex;

pub const MAX_CHAIN: usize = 16;
const HEAD_SLOT: usize = 8;
/// Most `cx_rig.2da` rows read: one row names one skeleton model, so a few thousand covers any module, and a
/// server-shipped table cannot make the first lookup walk (and cache) millions of rows.
const RIG_MAX_ROWS: i32 = 8192;

/// The engine's row count for `cx_rig.2da`, clamped to `0..=RIG_MAX_ROWS` (same shape as nameplate's
/// `damagelevels.2da` clamp).
fn rig_row_count(raw_rows: i32) -> i32 {
    raw_rows.clamp(0, RIG_MAX_ROWS)
}

const COLUMNS: [Option<&[u8]>; BONE_COUNT] = [
    Some(b"RTHIGH"),
    Some(b"RSHIN"),
    Some(b"RFOOT"),
    Some(b"LTHIGH"),
    Some(b"LSHIN"),
    Some(b"LFOOT"),
    Some(b"TORSO"),
    Some(b"NECK"),
    None,
    Some(b"PELVIS"),
    Some(b"RBICEP"),
    Some(b"RFOREARM"),
    Some(b"RHAND"),
    Some(b"LBICEP"),
    Some(b"LFOREARM"),
    Some(b"LHAND"),
];

pub const STOCK_NAMES: [&str; BONE_COUNT] = [
    "rthigh_g", "rshin_g", "rfoot_g", "lthigh_g", "lshin_g", "lfoot_g", "torso_g", "neck_g",
    "head_g", "pelvis_g", "rbicep_g", "rforearm_g", "rhand_g", "lbicep_g", "lforearm_g",
    "lhand_g",
];

pub type RigNames = [Vec<u8>; BONE_COUNT];
pub type RowMap = BTreeMap<String, [Vec<u8>; BONE_COUNT]>;

fn lowercase_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        out.push(ascii_lower(b) as char);
    }
    out
}

fn terminated_bytes(name: &[u8]) -> Vec<u8> {
    if name.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(name.len() + 1);
    for &b in name {
        out.push(ascii_lower(b));
    }
    out.push(0);
    out
}

fn stock_rig() -> Arc<RigNames> {
    let arr = core::array::from_fn(|i| terminated_bytes(STOCK_NAMES[i].as_bytes()));
    Arc::new(arr)
}

fn stock_row_array() -> [Vec<u8>; BONE_COUNT] {
    core::array::from_fn(|i| STOCK_NAMES[i].as_bytes().to_vec())
}

struct RigMapState {
    inited: bool,
    ready: bool,
    rules_sym: isize,
    in_module: bool,
    rows: Option<RowMap>,
    rigs: BTreeMap<(u64, u64, i32), Arc<RigNames>>,
    heads: BTreeMap<i32, (Vec<u8>, String)>,
    stock: Option<Arc<RigNames>>,
}

static CACHE_GEN: AtomicU64 = AtomicU64::new(1);

#[inline]
pub fn cache_gen() -> u64 {
    STATE.lock().edge();
    CACHE_GEN.load(Ordering::Acquire)
}

impl RigMapState {
    const fn new() -> Self {
        Self {
            inited: false,
            ready: false,
            rules_sym: 0,
            in_module: false,
            rows: None,
            rigs: BTreeMap::new(),
            heads: BTreeMap::new(),
            stock: None,
        }
    }

    fn stock(&mut self) -> Arc<RigNames> {
        if let Some(s) = &self.stock {
            return Arc::clone(s);
        }
        let s = stock_rig();
        self.stock = Some(Arc::clone(&s));
        s
    }

    fn edge(&mut self) {
        let now = game_gate::in_module();
        if now == self.in_module {
            return;
        }
        self.in_module = now;
        self.rows = None;
        self.rigs.clear();
        self.heads.clear();
        CACHE_GEN.fetch_add(1, Ordering::Release);
    }
}

static STATE: SpinMutex<RigMapState> = SpinMutex::new(RigMapState::new());
static DB_MODE: AtomicU8 = AtomicU8::new(0);

pub type DbModelKeyCb = unsafe extern "C" fn(gob: isize, out_lo: *mut u64, out_hi: *mut u64);
/// Writes `'\n'`-separated model chain names into `out_buf[..cap]`, returns byte count.
pub type DbModelChainCb = unsafe extern "C" fn(gob: isize, out_buf: *mut u8, cap: usize) -> usize;

static DB_MODEL_KEY_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DB_MODEL_CHAIN_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

pub fn set_db_callbacks(db_on: bool, key_cb: Option<DbModelKeyCb>, chain_cb: Option<DbModelChainCb>) {
    DB_MODE.store(u8::from(db_on), Ordering::Release);
    store_opt_fn(&DB_MODEL_KEY_CB, key_cb);
    store_opt_fn(&DB_MODEL_CHAIN_CB, chain_cb);
}

pub fn init() {
    let mut s = STATE.lock();
    if s.inited {
        return;
    }
    s.inited = true;
    s.rows = None;
    s.rigs.clear();
    s.heads.clear();
    CACHE_GEN.fetch_add(1, Ordering::Release);
    let classes_ok = builds::global().require_classes(&[
        "CNWCCreature",
        "CPathfindInformation",
        "CNWRules",
        "CTwoDimArrays",
        "C2DA",
    ]);
    let rules_sym = resolve_sym(SymId::Rules);
    let syms_ok = rules_sym > 0
        && fns::two_dim_get_cached2_da().is_some()
        && fns::c2_da_get_c_exo_string_entry().is_some()
        && fns::exo_string_init().is_some()
        && fns::exo_string_dtor().is_some();
    s.ready = classes_ok && syms_ok;
    s.rules_sym = if s.ready { rules_sym } else { 0 };
}

pub fn appearance(creature: isize) -> i32 {
    if creature == 0 || !STATE.lock().ready {
        return -1;
    }
    let pf = unsafe { CNWCCreature::new(creature).pathfind() };
    if pf.is_null() {
        -1
    } else {
        unsafe { pf.appearance() as i32 }
    }
}

fn two_dim_arrays(rules_sym: isize) -> Option<CTwoDimArrays> {
    if rules_sym == 0 {
        return None;
    }
    let rules = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(rules_sym as usize))
    };
    if rules == 0 {
        return None;
    }
    let arrays = unsafe { CNWRules::new(rules).two_dim_arrays() };
    if arrays == 0 {
        None
    } else {
        Some(CTwoDimArrays::new(arrays))
    }
}

fn read_cell_text(table: isize, row: i32, column: &[u8]) -> Option<String> {
    let get_entry = fns::c2_da_get_c_exo_string_entry()?;
    let col = OwnedExoString::new(column);
    #[repr(C, align(8))]
    struct AlignedExoCell([u8; 16]);
    let mut cell = AlignedExoCell([0u8; 16]);
    let ok = unsafe {
        get_entry(
            table,
            row,
            col.as_isize(),
            cell.0.as_mut_ptr() as usize as isize,
        )
    };
    let text = if ok != 0 {
        let (bytes, _) = unsafe { read_exo_bytes(cell.0.as_ptr(), 256) };
        if bytes.is_empty() {
            None
        } else {
            let mut s = String::with_capacity(bytes.len());
            for &b in bytes {
                s.push(b as char);
            }
            Some(s)
        }
    } else {
        None
    };
    unsafe { destroy_exo_string(cell.0.as_mut_ptr().cast()) };
    text
}

fn load_rows_if_needed(s: &mut RigMapState) -> Option<()> {
    if s.rows.is_some() {
        return Some(());
    }
    if !s.ready {
        s.rows = Some(BTreeMap::new());
        return Some(());
    }
    let arrays = two_dim_arrays(s.rules_sym)?;
    let get_2da = fns::two_dim_get_cached2_da()?;
    let name = OwnedExoString::new(b"cx_rig");
    let table = unsafe { get_2da(arrays.ptr, name.as_isize(), 0) };
    if cfg!(target_os = "windows") {
        // Win64 TwoDimGetCached2DA destroys its by-value CExoString copy.
        name.drop_shell_only();
    } else {
        drop(name);
    }

    let mut rows = BTreeMap::new();
    let count = if table == 0 {
        0
    } else {
        rig_row_count(unsafe { C2DA::new(table).rows() })
    };
    for r in 0..count {
        let Some(model) = read_cell_text(table, r, b"MODEL") else {
            continue;
        };
        let key = lowercase_string(&model);
        let cols: [Vec<u8>; BONE_COUNT] = core::array::from_fn(|i| match COLUMNS[i] {
            Some(col) => read_cell_text(table, r, col)
                .map(|v| v.into_bytes())
                .unwrap_or_default(),
            None => Vec::new(),
        });
        rows.entry(key).or_insert(cols);
    }
    if table != 0 {
        log::global_info(&alloc::format!(
            "RigMap: cx_rig.2da names {} skeleton(s)",
            rows.len()
        ));
    }
    s.rows = Some(rows);
    Some(())
}

pub fn head_resolved(row: i32) -> ((Vec<u8>, String), bool) {
    let mut s = STATE.lock();
    s.edge();
    if let Some(h) = s.heads.get(&row) {
        return (h.clone(), true);
    }
    let table = if row >= 0 {
        two_dim_arrays(s.rules_sym)
            .map(|t| unsafe { t.appearance() })
            .unwrap_or(0)
    } else {
        0
    };
    if row >= 0 && table == 0 {
        return (
            (
                terminated_bytes(STOCK_NAMES[HEAD_SLOT].as_bytes()),
                String::from(STOCK_NAMES[HEAD_SLOT]),
            ),
            false,
        );
    }
    let text = if table == 0 {
        String::from(STOCK_NAMES[HEAD_SLOT])
    } else {
        read_cell_text(table, row, b"HEAD_NAME")
            .unwrap_or_else(|| String::from(STOCK_NAMES[HEAD_SLOT]))
    };
    let lower = lowercase_string(&text);
    let term = terminated_bytes(lower.as_bytes());
    let entry = (term, lower);
    s.heads.insert(row, entry.clone());
    (entry, true)
}

pub fn head(row: i32) -> (Vec<u8>, String) {
    head_resolved(row).0
}

unsafe fn engine_model_key(gob: isize) -> (u64, u64) {
    if gob == 0 || !builds::global().has_offset(LayoutId::GobNode) {
        return (0, 0);
    }
    let g = Gob::new(gob);
    let m_ptr = unsafe { g.node().ptr };
    if m_ptr == 0 {
        return (0, 0);
    }
    let m = Model::new(m_ptr);
    let p = m.name_ptr();
    if p.is_null() {
        return (0, 0);
    }
    let mut n = 0usize;
    while n < 16 && unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    let bytes = unsafe { core::slice::from_raw_parts(p, n) };
    rig_key_bytes(bytes)
}

unsafe fn engine_model_chain(gob: isize) -> Vec<String> {
    let mut chain = Vec::new();
    if gob == 0 || !builds::global().has_offset(LayoutId::GobNode) {
        return chain;
    }
    let g = Gob::new(gob);
    let mut m_ptr = unsafe { g.node().ptr };
    while m_ptr != 0 && chain.len() < MAX_CHAIN {
        let m = Model::new(m_ptr);
        let p = m.name_ptr();
        if !p.is_null() {
            let mut n = 0usize;
            while n < 64 && unsafe { *p.add(n) } != 0 {
                n += 1;
            }
            let raw = unsafe { core::slice::from_raw_parts(p, n) };
            let mut s = String::with_capacity(n);
            for &b in raw {
                s.push(ascii_lower(b) as char);
            }
            chain.push(s);
        } else {
            chain.push(String::new());
        }
        m_ptr = unsafe { m.super_().ptr };
    }
    chain
}

fn body_key_and_chain(body: isize, db: bool) -> ((u64, u64), Vec<String>) {
    if db {
        let mut lo = 0u64;
        let mut hi = 0u64;
        if let Some(cb) = unsafe { read_trampoline::<DbModelKeyCb>(&DB_MODEL_KEY_CB) } {
            unsafe { cb(body, &mut lo, &mut hi) };
        }
        let mut chain = Vec::new();
        if let Some(cb) = unsafe { read_trampoline::<DbModelChainCb>(&DB_MODEL_CHAIN_CB) } {
            let mut buf = [0u8; 512];
            let n = unsafe { cb(body, buf.as_mut_ptr(), buf.len()) }.min(buf.len());
            for part in buf[..n].split(|&b| b == b'\n') {
                if !part.is_empty() {
                    let mut s = String::with_capacity(part.len());
                    for &b in part {
                        s.push(ascii_lower(b) as char);
                    }
                    chain.push(s);
                }
            }
        }
        ((lo, hi), chain)
    } else {
        unsafe { (engine_model_key(body), engine_model_chain(body)) }
    }
}

pub fn build_for_chain(chain: &[String], head_lower: &[u8], rows: &RowMap) -> RigNames {
    let mut found: Option<&[Vec<u8>; BONE_COUNT]> = None;
    for model in chain {
        let k = lowercase_string(model);
        if let Some(r) = rows.get(&k) {
            found = Some(r);
            break;
        }
    }
    let fallback = stock_row_array();
    let base = found.unwrap_or(&fallback);
    core::array::from_fn(|i| {
        if i == HEAD_SLOT {
            terminated_bytes(head_lower)
        } else {
            terminated_bytes(&base[i])
        }
    })
}

/// Resolve the 16-bone rig for `body` and `appearance` row (`-1` = none), plus whether it is safe to cache.
pub fn rig_of_resolved(body: isize, row: i32, db: bool) -> (Arc<RigNames>, bool) {
    let use_db = db || DB_MODE.load(Ordering::Acquire) != 0;
    let key = if use_db {
        let mut lo = 0u64;
        let mut hi = 0u64;
        if let Some(cb) = unsafe { read_trampoline::<DbModelKeyCb>(&DB_MODEL_KEY_CB) } {
            unsafe { cb(body, &mut lo, &mut hi) };
        }
        (lo, hi)
    } else {
        unsafe { engine_model_key(body) }
    };
    {
        let mut s = STATE.lock();
        s.edge();
        if let Some(rig) = s.rigs.get(&(key.0, key.1, row)) {
            return (Arc::clone(rig), true);
        }
        if load_rows_if_needed(&mut s).is_none() {
            return (s.stock(), false);
        }
    }
    let (_, chain) = body_key_and_chain(body, use_db);
    let ((_, head_text), head_ok) = head_resolved(row);
    let mut s = STATE.lock();
    s.edge();
    if let Some(rig) = s.rigs.get(&(key.0, key.1, row)) {
        return (Arc::clone(rig), true);
    }
    let Some(rows) = s.rows.as_ref() else {
        return (s.stock(), false);
    };
    let built = Arc::new(build_for_chain(&chain, head_text.as_bytes(), rows));
    if head_ok {
        s.rigs.insert((key.0, key.1, row), Arc::clone(&built));
    }
    (built, head_ok)
}

/// Resolve the 16-bone rig for `body` and `appearance` row (`-1` = none).
pub fn rig_of(body: isize, row: i32, db: bool) -> Arc<RigNames> {
    rig_of_resolved(body, row, db).0
}

/// Swap the module row override table (used by SelfChecks) and return the previous boxed table token.
pub fn swap_rows(new_rows: Option<RowMap>) -> Option<RowMap> {
    let mut s = STATE.lock();
    s.edge();
    let prev = core::mem::replace(&mut s.rows, new_rows);
    s.rigs.clear();
    s.heads.clear();
    CACHE_GEN.fetch_add(1, Ordering::Release);
    prev
}

/// Read a 2DA cell as text, returning `None` for null table, empty column, unresolved symbols, or blank cell.
pub fn cell_text(table: isize, row: i32, column: &[u8]) -> Option<String> {
    if table == 0 || column.is_empty() || fns::exo_string_init().is_none() {
        return None;
    }
    read_cell_text(table, row, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rig_row_count_clamps_hostile_tables() {
        assert_eq!(rig_row_count(-5), 0);
        assert_eq!(rig_row_count(0), 0);
        assert_eq!(rig_row_count(120), 120);
        assert_eq!(rig_row_count(RIG_MAX_ROWS), RIG_MAX_ROWS);
        assert_eq!(rig_row_count(i32::MAX), RIG_MAX_ROWS);
    }
}
