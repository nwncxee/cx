//! C ABI of the model cache's store (`cx_core::alloy::assets::model_store`), of the reads on their way and of the threads that
//! do them (`cx_host`'s `model_workers`), C# side `managed/Alloy/Mdl/ModelCache.Store.cs`.
//!
//! # Safety, for every call here
//! A store came from `cxrs_models_new` and is used by the game's thread alone. A name is read for its length during the call,
//! and a pointer has room for what its call writes. An id or a seat may be any number.

use alloc::boxed::Box;

use cx_core::alloy::assets::model_cache::strcasecmp_ascii;
use cx_core::alloy::assets::model_jobs::{Done, ModelJobs};
use cx_core::alloy::assets::model_store::{Filed, Held, ModelCounts, ModelId, ModelStore, Released};
use cx_host::platform::thread::OsMutexGuard;
use cx_host::services::alloy::model_workers::{self as workers, Gate, Run, gate};

use super::textures::{exports, give};
use crate::bytes_from_raw as name_of;

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_models_new() -> *mut ModelStore {
    Box::into_raw(Box::default())
}

/// Takes the store back.
///
/// # Safety
/// The module's, and nothing uses the store after.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_models_free(s: *mut ModelStore) {
    if !s.is_null() {
        // SAFETY: the caller's.
        drop(unsafe { Box::from_raw(s) });
    }
}

/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_strcasecmp(a: *const u8, a_len: usize, b: *const u8, b_len: usize) -> i32 {
    // SAFETY: the caller's.
    unsafe { strcasecmp_ascii(name_of(a, a_len), name_of(b, b_len)) }
}

/// What the first look at a name found.
#[repr(u8)]
pub enum Asked {
    /// Reads came back that are to be filed first. Nothing was counted.
    FileFirst = 0,
    Hit = 1,
    Miss = 2,
}

/// The model of that name with one reference more, unless reads wait to be filed: one call a request that hits.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_models_ask(s: *mut ModelStore, name: *const u8, len: usize, out: *mut Held) -> Asked {
    if gate().jobs.finished() > 0 {
        return Asked::FileFirst;
    }
    // SAFETY: the caller's.
    if unsafe { give(out, (*s).ask(name_of(name, len))) } != 0 { Asked::Hit } else { Asked::Miss }
}

/// One frame. 0 when there is nothing to file, to let go of or to evict.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_models_tick(s: *mut ModelStore, budget: i64) -> i32 {
    // SAFETY: the caller's.
    let work = unsafe { (*s).tick(budget) };
    i32::from(work || gate().jobs.finished() > 0)
}

/// Exports that step the store.
macro_rules! store {
    ($($(#[$doc:meta])* fn $name:ident($s:ident $(, $arg:ident: $ty:ty)*) $(-> $ret:ty)? $body:block)*) => {$(
        $(#[$doc])*
        ///
        /// # Safety
        /// The module's.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn $name(s: *mut ModelStore $(, $arg: $ty)*) $(-> $ret)? {
            #[allow(unused_unsafe, reason = "not every body reads a pointer")]
            // SAFETY: the caller's.
            unsafe {
                let $s = &mut *s;
                $body
            }
        }
    )*};
}

store! {
    fn cxrs_models_find(s, name: *const u8, len: usize) -> ModelId { s.find(name_of(name, len)) }
    fn cxrs_models_take(s, name: *const u8, len: usize, out: *mut Held) -> i32 { give(out, s.take(name_of(name, len))) }
    fn cxrs_models_add_ref(s, id: ModelId) -> i32 { i32::from(s.add_ref(id)) }
    fn cxrs_models_holds(s, id: ModelId) -> i32 { i32::from(s.holds(id)) }
    /// -1 when no model has that id.
    fn cxrs_models_refs(s, id: ModelId) -> i32 { s.refs(id) }
    fn cxrs_models_depth(s, id: ModelId) -> i32 { s.depth(id) }
    fn cxrs_models_resident(s) -> i32 { s.resident() as i32 }
    fn cxrs_models_nth(s, i: i32) -> ModelId { usize::try_from(i).map_or(ModelId::NONE, |i| s.nth(i)) }
    fn cxrs_models_slots(s) -> i32 { s.slots() as i32 }
    fn cxrs_models_in_slot(s, i: i32) -> ModelId { usize::try_from(i).map_or(ModelId::NONE, |i| s.in_slot(i)) }
    fn cxrs_models_referenced(s) -> i32 { s.referenced() as i32 }
    fn cxrs_models_bytes(s) -> i64 { s.bytes() }
    fn cxrs_models_idle_bytes(s) -> i64 { s.idle_bytes() }
    fn cxrs_models_unasked(s) -> i32 { s.unasked() }
    fn cxrs_models_counts(s, out: *mut ModelCounts) { out.write(s.counts()); }
    fn cxrs_models_reset_counts(s) { s.reset_counts(); }

    fn cxrs_models_file(s, name: *const u8, len: usize, stated: *const u8, stated_len: usize, bytes: i64, out: *mut Filed) {
        out.write(s.file(name_of(name, len), name_of(stated, stated_len), bytes));
    }
    fn cxrs_models_release(s, id: ModelId, budget: i64, out: *mut Released) { out.write(s.release(id, budget)); }
    /// The next model to evict so that the idle ones fit, or none.
    fn cxrs_models_over(s, budget: i64) -> ModelId { s.over(budget) }
    fn cxrs_models_least_recent(s) -> ModelId { s.least_recent() }
    /// Writes the supermodel whose reference is the caller's to give back. 0 when no model has that id.
    fn cxrs_models_evict(s, id: ModelId, sup: *mut ModelId) -> i32 { give(sup, s.evict(id)) }
    /// Writes the model that leaves with the read-ahead's reference, or none. 0 when no read-ahead is that old.
    fn cxrs_models_retire(s, grace: i64, victim: *mut ModelId) -> i32 { give(victim, s.retire(grace)) }
    /// What becomes of the next model, as `Edge` numbers it.
    fn cxrs_models_module_edge(s, at: *mut i32, victim: *mut ModelId) -> u8 {
        let (edge, id) = s.module_edge(&mut *at);
        victim.write(id);
        edge as u8
    }
    /// Writes the model that is to leave, or none when it is still held. 0 when the name is not resident.
    fn cxrs_models_reload(s, name: *const u8, len: usize, victim: *mut ModelId) -> i32 { give(victim, s.reload(name_of(name, len))) }
    fn cxrs_models_clear(s) { s.clear(); }

    fn cxrs_models_unchained(s, id: ModelId) -> i32 { i32::from(s.unchained(id)) }
    /// As `Chain` numbers it. `slot` is what `cxrs_models_chain_end` takes.
    fn cxrs_models_chain_begin(s, id: ModelId, has_super: i32, slot: *mut i32) -> u8 {
        let (chain, at) = s.chain_begin(id, has_super != 0);
        slot.write(at);
        chain as u8
    }
    fn cxrs_models_chain_end(s, slot: i32) { s.chain_end(slot); }
    /// As `Link` numbers it.
    fn cxrs_models_link(s, id: ModelId, sup: ModelId) -> u8 { s.link(id, sup) as u8 }

    /// 1 when the model is resident, and the offer is counted.
    fn cxrs_models_offer(s, name: *const u8, len: usize) -> i32 { i32::from(s.offer(name_of(name, len))) }
    fn cxrs_models_refusal(s, name: *const u8, len: usize) -> i32 { s.refusal(name_of(name, len)) }
    fn cxrs_models_refuse(s, name: *const u8, len: usize) -> i32 { s.refuse(name_of(name, len)) }
    fn cxrs_models_repeat(s) { s.repeat(); }
    fn cxrs_models_forgive(s, name: *const u8, len: usize) -> i32 { s.forgive(name_of(name, len)) }
    fn cxrs_models_forgive_all(s) { s.forgive_all(); }
}

// ---- the reads on their way ----

/// Starts up to `n` workers, the first time: how many there are, 0 when the OS gives none.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_model_workers_start(n: i32, run: Run) -> i32 {
    workers::start(n.max(0) as usize, run) as i32
}

/// The workers rest unless the game waits, and take one job at a time, while this is on.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_model_workers_by_hand(on: i32) {
    workers::by_hand(on != 0);
}

/// Reads the next job on this thread. 0 when none is queued.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_model_workers_step() -> i32 {
    i32::from(workers::step())
}

/// Waits until the job is read, `limit_ms` at most. 0 when it was not in that time.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_model_workers_wait(seat: i32, limit_ms: i32) -> i32 {
    i32::from(workers::wait(seat, limit_ms.max(0) as u32))
}

/// Queues the job of a seat that was just rented, and wakes a worker.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_jobs_queue(seat: i32, name: *const u8, len: usize, urgent: i32) {
    // SAFETY: the caller's.
    let name = unsafe { name_of(name, len) };
    workers::queued(|j| j.queue(seat, name, urgent != 0));
}

/// The seat of the job that reads that name already. -1 when there is none.
///
/// # Safety
/// The module's.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_jobs_join(name: *const u8, len: usize, urgent: i32) -> i32 {
    // SAFETY: the caller's.
    let name = unsafe { name_of(name, len) };
    workers::queued(|j| j.join(name, urgent != 0)).unwrap_or(-1)
}

/// The queues behind the gate.
struct Jobs(OsMutexGuard<'static, Gate>);

impl core::ops::Deref for Jobs {
    type Target = ModelJobs;
    fn deref(&self) -> &ModelJobs {
        &self.0.jobs
    }
}

impl core::ops::DerefMut for Jobs {
    fn deref_mut(&mut self) -> &mut ModelJobs {
        &mut self.0.jobs
    }
}

fn jobs() -> Jobs {
    Jobs(gate())
}

exports! {
    jobs;

    fn cxrs_model_jobs_rent(j) -> i32 { j.rent() }
    fn cxrs_model_jobs_next_done(j, out: *mut Done) -> i32 { give(out, j.next_done()) }
    fn cxrs_model_jobs_finished(j) -> i32 { j.finished() as i32 }
    /// 0 when nothing of that name was on its way.
    fn cxrs_model_jobs_cancel(j, name: *const u8, len: usize) -> i32 { i32::from(j.cancel(name_of(name, len))) }
    fn cxrs_model_jobs_abandon(j) { j.abandon(); }
    /// Is the seat a job's still?
    fn cxrs_model_jobs_used(j, seat: i32) -> i32 { i32::from(j.used(seat)) }
    fn cxrs_model_jobs_read(j) -> i64 { j.read() }
    fn cxrs_model_jobs_reset_read(j) { j.reset_read(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::assets::model_store::{Filing, Gave};

    #[test]
    fn a_model_comes_is_held_and_goes_over_the_calls_csharp_makes() {
        // SAFETY: every pointer is to a value of this test, or null with no length.
        unsafe {
            let s = cxrs_models_new();
            let mut held = Held::default();
            assert!(matches!(cxrs_models_ask(s, b"a".as_ptr(), 1, &mut held), Asked::Miss));
            let mut filed = Filed { id: ModelId::NONE, filing: Filing::Full, renamed: 9 };
            cxrs_models_file(s, b"a".as_ptr(), 1, core::ptr::null(), 0, 50, &mut filed);
            assert_eq!((filed.filing, filed.renamed, cxrs_models_nth(s, 0)), (Filing::Filed, 0, filed.id));
            assert!(matches!(cxrs_models_ask(s, b"A".as_ptr(), 1, &mut held), Asked::Hit));
            assert_eq!(held, Held { id: filed.id, unchained: 1 });
            let mut slot = 7;
            assert_eq!((cxrs_models_chain_begin(s, held.id, 0, &mut slot), slot, cxrs_models_unchained(s, held.id)), (0, -1, 0));
            let mut out = Released { victim: ModelId::NONE, gave: Gave::Nothing };
            cxrs_models_release(s, held.id, 0, &mut out);
            assert_eq!(out, Released { victim: held.id, gave: Gave::Back });
            let mut sup = held.id;
            assert_eq!((cxrs_models_evict(s, held.id, &mut sup), sup, cxrs_models_evict(s, held.id, &mut sup)), (1, ModelId::NONE, 0));
            // What C# passes may be any number
            for wild in [0, 1, u64::MAX, held.id.0] {
                let id = ModelId(wild);
                assert_eq!((cxrs_models_holds(s, id), cxrs_models_add_ref(s, id), cxrs_models_refs(s, id)), (0, 0, -1));
                assert_eq!((cxrs_models_link(s, id, id), cxrs_models_depth(s, id)), (1, -1));
            }
            assert_eq!((cxrs_models_nth(s, -1), cxrs_models_nth(s, i32::MAX)), (ModelId::NONE, ModelId::NONE));
            cxrs_models_free(s);
            cxrs_models_free(core::ptr::null_mut());
        }
    }
}
