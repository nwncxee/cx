//! C ABI of the texture registry's work queues (`cx_core::graphics::tex_work`), C# side `managed/Alloy/Db/TexRegistry.Work.cs`.
//!
//! # Safety, for every call here
//! The caller holds the gate the decode workers wait on, a lane is one of the three, and a pointer has room for what its
//! call writes.

use alloc::boxed::Box;

use cx_core::graphics::tex_work::{Flow, Landed, Lane, Moving, Ready, Seen, TexWork, Ticket};
use cx_host::services::alloy::textures::work;

use super::textures::{exports, give, room};

exports! {
    work;

    /// May another whole image load?
    fn cxrs_work_room(w) -> i32 { i32::from(w.room()) }
    fn cxrs_work_wait(w, id: u32, revision: u32) { w.wait(id, revision); }
    /// The slot that waited longest, or 0 for none or no room.
    fn cxrs_work_next_waiting(w) -> u32 { w.next_waiting().unwrap_or(0) }
    fn cxrs_work_offer(w, ticket: *const Ticket) { w.offer(*ticket); }
    fn cxrs_work_next_landed(w, out: *mut Landed) -> i32 { give(out, w.next_landed()) }
    /// 0 for none.
    fn cxrs_work_next_reminted(w) -> u32 { w.next_reminted().unwrap_or(0) }
    fn cxrs_work_in_flight(w) -> i32 { w.in_flight() }
    fn cxrs_work_fast_in_flight(w) -> i32 { w.fast_in_flight() }

    fn cxrs_work_start(w, hold: i32, out: *mut Ticket) -> i32 { give(out, w.start(hold != 0)) }
    /// 0 when the job is the caller's to let go of.
    fn cxrs_work_hand_back(w, ticket: *const Ticket) -> i32 { i32::from(w.hand_back(*ticket)) }

    fn cxrs_work_begin_drain(w, hold: i32, transfers: i32, start: i64, budget: i64) {
        w.begin_drain(hold != 0, transfers != 0, start, budget);
    }
    fn cxrs_work_ready(w, lane: Lane, now: i64, out: *mut Ready) -> i32 { give(out, w.ready(lane, now)) }
    fn cxrs_work_take(w, lane: Lane, now: i64, out: *mut Ticket) -> i32 { give(out, w.take(lane, now)) }
    fn cxrs_work_publish(w, landed: *const Landed) { w.publish(*landed); }
    fn cxrs_work_remint(w, id: u32) { w.remint(id); }

    fn cxrs_work_next_tag(w) -> u32 { w.next_tag() }
    fn cxrs_work_moves(w, tag: u32, moving: *const Moving) { w.moves(tag, *moving); }
    /// Takes the upload that tag names; 0 when it was dropped.
    fn cxrs_work_moved(w, tag: u32, out: *mut Moving) -> i32 { give(out, w.moved(tag)) }
    fn cxrs_work_drop_moving(w) { w.drop_moving(); }
    fn cxrs_work_device_lost(w) { w.device_lost(); }
    /// A note nobody will read, or -1.
    fn cxrs_work_next_dropped(w) -> i32 { w.next_dropped().unwrap_or(-1) }

    /// A job nobody will upload, or -1.
    fn cxrs_work_next_dropped_job(w) -> i32 { w.next_dropped_job().unwrap_or(-1) }

    /// Leaves the queues empty for a check.
    fn cxrs_work_set_aside(w) -> *mut TexWork { Box::into_raw(Box::new(core::mem::take(w))) }
    /// `had` came from the call above and is not used again.
    fn cxrs_work_put_back(w, had: *mut TexWork) { *w = *Box::from_raw(had); }
    /// A queue by number into `out`; how many it holds.
    fn cxrs_work_listed(w, which: i32, out: *mut Seen, cap: i32) -> i32 {
        let (out, mut n) = (room(out, cap), 0);
        w.listed(which as usize, &mut |s| {
            if let Some(to) = out.get_mut(n) {
                *to = s;
            }
            n += 1;
        });
        n as i32
    }
    fn cxrs_work_flow(w, out: *mut Flow) { out.write(w.flow()); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_goes_through_the_c_calls() {
        assert_eq!([size_of::<Ticket>(), size_of::<Landed>(), size_of::<Moving>(), size_of::<Flow>()], [40, 48, 64, 48]);
        // SAFETY: the one test of the process that touches the queues, on one thread.
        unsafe {
            let had = cxrs_work_set_aside();
            let mut t = Ticket { bytes: 5, queue_bytes: 6, id: 7, revision: 1, job: 3, device: 0, lane: Lane::Fast };
            cxrs_work_offer(&t);
            assert_eq!((cxrs_work_in_flight(), cxrs_work_fast_in_flight(), cxrs_work_room()), (1, 1, 1));
            assert_eq!(cxrs_work_start(0, &mut t), 1);
            assert_eq!(cxrs_work_hand_back(&t), 1);
            cxrs_work_begin_drain(0, 1, 0, 9);
            let (mut r, mut f) = (Ready::default(), Flow::default());
            cxrs_work_flow(&mut f);
            assert_eq!((cxrs_work_ready(Lane::Fast, 0, &mut r), r.bytes, f.out_bytes[1]), (1, 5, 6));
            assert_eq!((cxrs_work_take(Lane::Fast, 0, &mut t), t.job, cxrs_work_take(Lane::Fast, 0, &mut t)), (1, 3, 0));
            let tag = cxrs_work_next_tag();
            cxrs_work_moves(tag, &Moving { result: Landed { note: 2, ..Landed::default() }, ..Moving::default() });
            let mut seen = [Seen::default(); 1];
            assert_eq!((cxrs_work_listed(6, seen.as_mut_ptr(), 1), seen[0].name), (1, tag));
            cxrs_work_device_lost();
            assert_eq!((cxrs_work_next_dropped(), cxrs_work_next_dropped(), cxrs_work_next_dropped_job()), (2, -1, -1));
            assert_eq!(cxrs_work_hand_back(&t), 0);
            cxrs_work_put_back(had);
        }
    }
}
