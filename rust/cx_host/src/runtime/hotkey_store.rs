//! Host singleton backing `HotkeyStore` per-server consent sections and active session keys.

use alloc::format;
use alloc::vec::Vec;

use cx_core::services::hotkey_store::{
    ActivateOutcome, HotkeySessionStore, hotkey_store_new, is_valid_token, parse_cfg_text,
};

use crate::platform::sync::{LazyGlobal, SpinMutex};

static STORE: LazyGlobal<SpinMutex<HotkeySessionStore>> = LazyGlobal::new();

#[inline]
fn store() -> &'static SpinMutex<HotkeySessionStore> {
    STORE.get_or_init(|| SpinMutex::new(hotkey_store_new()))
}

pub fn load_cfg_text(text: &[u8]) -> (usize, usize, usize) {
    let parsed = parse_cfg_text(text);
    let sections_count = parsed.sections.len();
    let legacy = parsed.legacy_count;
    let malformed = parsed.malformed_count;
    let mut g = store().lock();
    g.load_sections(parsed.sections);
    (sections_count, legacy, malformed)
}

pub fn begin_session() {
    store().lock().begin_session();
}

pub fn activate(raw_tok: &[u8]) -> ActivateOutcome {
    store().lock().activate(raw_tok)
}

pub fn capture(keys: &[i32]) {
    store().lock().capture(keys);
}

pub fn grant(keys: &[i32], minted_tok: &[u8]) -> Option<Vec<u8>> {
    store().lock().grant(keys, minted_tok)
}

pub fn set_active(keys: &[i32]) {
    store().lock().set_active(keys);
}

pub fn forget_all() {
    store().lock().forget_all();
}

pub fn has_active_token() -> bool {
    store().lock().active_token.is_some()
}

pub fn consented_snapshot() -> Vec<i32> {
    store().lock().consented.clone()
}

pub fn armed_snapshot() -> Vec<i32> {
    store().lock().armed.clone()
}

pub fn format_cfg_text() -> Vec<u8> {
    let mut out = Vec::from(
        b"# CX hotkeys -- per-server consent. One [token=<hex>] section per server;\n# one SDL keycode per line under it. Deleting a section revokes that server's consent.\n".as_slice(),
    );
    let g = store().lock();
    for sec in &g.sections {
        if !is_valid_token(&sec.token) {
            continue;
        }
        out.push(b'\n');
        out.extend_from_slice(b"[token=");
        out.extend_from_slice(&sec.token);
        out.extend_from_slice(b"]\n");
        let mut keys = sec.keys.clone();
        keys.sort_unstable();
        for code in keys {
            out.extend_from_slice(format!("{code}\n").as_bytes());
        }
    }
    out
}
