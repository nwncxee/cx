//! Host singleton backing `ServerPolicy`, `PolicyRefusals`, and knob hold allowlists.

use alloc::vec::Vec;
use core::sync::atomic::{AtomicI32, Ordering};

use cx_core::framework::policy_store::{
    PropStore, RefusalEntry, RefusalKind, RefusalRing, ascii_starts_with_ignore_case,
    ascii_to_lower, parse_policy_bool, prop_store_new, refusal_kind_of, refusal_ring_new,
};

use crate::platform::sync::{LazyGlobal, SpinMutex};

pub struct PolicyHost {
    pub props: PropStore,
    pub refusals: RefusalRing,
    pub holdable: Vec<Vec<u8>>,
}

static STATE: LazyGlobal<SpinMutex<PolicyHost>> = LazyGlobal::new();
static EPOCH: AtomicI32 = AtomicI32::new(0);
static SESSION: AtomicI32 = AtomicI32::new(0);
static LAST_REFUSAL_SEQ: AtomicI32 = AtomicI32::new(0);

fn host() -> &'static SpinMutex<PolicyHost> {
    STATE.get_or_init(|| {
        SpinMutex::new(PolicyHost {
            props: prop_store_new(),
            refusals: refusal_ring_new(),
            holdable: Vec::new(),
        })
    })
}

#[inline]
fn sync_atomics(h: &PolicyHost) {
    EPOCH.store(h.props.epoch, Ordering::Release);
    SESSION.store(h.props.session, Ordering::Release);
    LAST_REFUSAL_SEQ.store(h.refusals.last_seq, Ordering::Release);
}

#[inline]
pub fn epoch() -> i32 {
    EPOCH.load(Ordering::Acquire)
}

#[inline]
pub fn session() -> i32 {
    SESSION.load(Ordering::Acquire)
}

#[inline]
pub fn last_refusal_seq() -> i32 {
    LAST_REFUSAL_SEQ.load(Ordering::Acquire)
}

pub fn bump_epoch() -> i32 {
    let mut g = host().lock();
    let e = g.props.bump_epoch();
    EPOCH.store(e, Ordering::Release);
    e
}

pub fn bump_session() -> i32 {
    let mut g = host().lock();
    let s = g.props.bump_session();
    SESSION.store(s, Ordering::Release);
    s
}

pub fn allow_knobs(prefix: &[u8]) {
    let p_lower = ascii_to_lower(prefix);
    let mut g = host().lock();
    if !g.holdable.iter().any(|existing| existing == &p_lower) {
        g.holdable.push(p_lower);
    }
}

pub fn forbid_knobs(prefix: &[u8]) {
    let p_lower = ascii_to_lower(prefix);
    let mut g = host().lock();
    g.holdable.retain(|existing| existing != &p_lower);
}

pub fn is_holdable(key: &[u8]) -> bool {
    let g = host().lock();
    g.holdable
        .iter()
        .any(|p| ascii_starts_with_ignore_case(key, p))
}

pub fn prop_count() -> usize {
    host().lock().props.props.len()
}

pub fn stamp_count() -> usize {
    host().lock().props.stamps.len()
}

pub fn reset_props_and_epoch() {
    let mut g = host().lock();
    g.props.props.clear();
    g.props.held_bytes = 0;
    g.props.epoch = 0;
    sync_atomics(&g);
}

pub fn set_prop(key: &[u8], val: &[u8]) -> bool {
    let mut g = host().lock();
    let ok = g.props.set(key, val);
    sync_atomics(&g);
    ok
}

pub fn release_prefix(prefix: &[u8]) {
    let mut g = host().lock();
    g.props.release_prefix(prefix);
    g.refusals.forget_prefix(prefix);
    sync_atomics(&g);
}

pub fn clear() {
    let mut g = host().lock();
    g.props.clear();
    g.refusals.forget_prefix(b"");
    sync_atomics(&g);
}

pub fn has_prefix(prefix: &[u8]) -> bool {
    host().lock().props.has_prefix(prefix)
}

pub fn try_get_prop(key: &[u8]) -> Option<Vec<u8>> {
    host().lock().props.get(key).map(|v| v.to_vec())
}

pub fn prop_at(idx: usize) -> Option<(Vec<u8>, Vec<u8>)> {
    let g = host().lock();
    g.props
        .props
        .get(idx)
        .map(|p| (p.key_orig.clone(), p.value.clone()))
}

/// Runs `f` on every property, its key as the server wrote it. `f` must not call back into this module.
pub fn each_prop(mut f: impl FnMut(&[u8], &[u8])) {
    let g = host().lock();
    for p in &g.props.props {
        f(&p.key_orig, &p.value);
    }
}

pub fn stamp(key: &[u8]) -> i32 {
    host().lock().props.stamp(key)
}

/// Read a boolean policy property with invalid-value refusal logging matching `ServerPolicy.Bool`.
pub fn get_bool(key: &[u8], def: bool) -> bool {
    let mut g = host().lock();
    let Some(raw) = g.props.get(key) else {
        return def;
    };
    if let Some(b) = parse_policy_bool(raw) {
        return b;
    }
    let bad = raw.to_vec();
    let kind = refusal_kind_of(key);
    g.refusals
        .add(kind, key, &bad, b"not 1/0, true/false, on/off or yes/no", false);
    LAST_REFUSAL_SEQ.store(g.refusals.last_seq, Ordering::Release);
    def
}

/// `local_only`: listed by `/policy` but never relayed to the server (`RefusalEntry::local_only`).
pub fn refusal_add(
    kind: RefusalKind,
    key: &[u8],
    value: &[u8],
    reason: &[u8],
    local_only: bool,
) -> bool {
    let mut g = host().lock();
    let changed = g.refusals.add(kind, key, value, reason, local_only);
    LAST_REFUSAL_SEQ.store(g.refusals.last_seq, Ordering::Release);
    changed
}

pub fn refusal_forget(key: &[u8]) {
    let mut g = host().lock();
    g.refusals.forget(key);
}

pub fn refusal_forget_prefix(prefix: &[u8]) {
    let mut g = host().lock();
    g.refusals.forget_prefix(prefix);
    LAST_REFUSAL_SEQ.store(g.refusals.last_seq, Ordering::Release);
}

pub fn refusal_dropped() -> usize {
    host().lock().refusals.dropped
}

pub fn refusal_count() -> usize {
    host().lock().refusals.entries.len()
}

pub fn refusal_all() -> Vec<RefusalEntry> {
    host().lock().refusals.entries.clone()
}

pub fn refusals_since(after_seq: i32) -> Vec<RefusalEntry> {
    host()
        .lock()
        .refusals
        .entries
        .iter()
        .filter(|e| e.seq > after_seq)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_policy_singleton_tracks_epochs_and_bool_refusals() {
        clear();
        allow_knobs(b"inv.");
        assert!(is_holdable(b"INV.gold"));
        assert!(!is_holdable(b"ui.font"));
        forbid_knobs(b"inv.");
        assert!(!is_holdable(b"inv.gold"));

        let e0 = epoch();
        assert!(set_prop(b"daynight.server", b"1"));
        assert!(epoch() > e0);
        assert!(get_bool(b"DayNight.Server", false));

        assert!(set_prop(b"daynight.server", b"bogus"));
        assert!(!get_bool(b"daynight.server", false));
        assert_eq!(refusal_count(), 1);
        clear();
        assert_eq!(refusal_count(), 0);
        assert_eq!(prop_count(), 0);
    }
}
