//! The stall report: every graphics-queue submit leaves a note of what it waited on,
//! and the first wait that runs out its limit writes each queue's counters and the oldest unfinished submits
//! to the log, once a session. A stalled queue then names itself, where a bare timeout says only that
//! something never finished.

use arrayvec::ArrayString;
use core::fmt::Write;
use cx_core::graphics::vk::backend::timing::{vk_stall_note_pending, vk_stall_ring_start, vk_stall_verdict};
use cx_core::graphics::vk::backend::types::{STALL_VERDICT_ACQUIRE, STALL_VERDICT_ASYNC, STALL_VERDICT_TRANSFER};

use crate::backend::{Backend, Shared};
use crate::device::sync::{self, Lane};
use crate::error::LineBuf;

/// Submits remembered.
pub const STALL_RING: usize = 64;
/// The most unfinished submits the report prints.
pub const STALL_SHOWN: usize = 6;

/// One graphics-queue submit: the timeline value it signals (0 off the timeline), the counted submits queued
/// before it, whether it waits an acquire semaphore, the async and transfer values it waits (0 none), and the
/// list's name (cut to fit; no allocation per submit).
#[derive(Clone, Copy, Debug)]
pub struct SubmitNote {
    pub value: i64,
    pub after: i64,
    pub acquire: bool,
    pub async_wait: i64,
    pub transfer_wait: i64,
    pub name: ArrayString<48>,
}

impl SubmitNote {
    const EMPTY: SubmitNote =
        SubmitNote { value: 0, after: 0, acquire: false, async_wait: 0, transfer_wait: 0, name: ArrayString::new_const() };

    /// A note named `name`, cut at a char boundary to fit.
    pub fn new(value: i64, after: i64, acquire: bool, async_wait: i64, transfer_wait: i64, name: &str) -> Self {
        let mut n = Self { value, after, acquire, async_wait, transfer_wait, name: ArrayString::new() };
        let cut = crate::error::floor_char_boundary(name, n.name.capacity());
        n.name.push_str(&name[..cut]);
        n
    }
}

/// Stall state: the ring of notes, how many were ever noted, whether the report was said, and the waits that ran past
/// their first limit.
pub struct StallCheck {
    pub(crate) ring: [SubmitNote; STALL_RING],
    pub(crate) count: u64,
    pub(crate) said: bool,
    pub(crate) waits: u32,
    /// A wait ran out all its rounds and none has ended since.
    pub(crate) gave_up: bool,
}

impl StallCheck {
    /// Nothing noted.
    pub const fn new() -> Self {
        Self { ring: [SubmitNote::EMPTY; STALL_RING], count: 0, said: false, waits: 0, gave_up: false }
    }

    /// The rounds the next wait gets: all of them, or one while the GPU is given up on, so that a stuck one costs its
    /// 10 s once and not at every wait after.
    pub(crate) const fn rounds(&self) -> u32 {
        if self.gave_up { 1 } else { sync::WAIT_ROUNDS }
    }
}

/// Notes one graphics-queue submit. Game thread; no allocation.
pub(crate) fn note_submit(b: &mut Backend, n: SubmitNote) {
    let st = &mut b.dev.stall;
    st.ring[(st.count % STALL_RING as u64) as usize] = n;
    st.count = st.count.wrapping_add(1);
}

/// What holds the submit `n` back, given the async and transfer counters as read: the first of its waits that
/// has not been met, else the GPU itself.
pub(crate) fn verdict(n: &SubmitNote, async_done: i64, transfer_done: i64, out: &mut dyn Write) {
    let _ = match vk_stall_verdict(n.transfer_wait, n.async_wait, n.acquire, async_done, transfer_done) {
        STALL_VERDICT_TRANSFER => write!(out, "the TRANSFER queue has not reached {} (at {})", n.transfer_wait, transfer_done),
        STALL_VERDICT_ASYNC => write!(out, "the ASYNC queue has not reached {} (at {})", n.async_wait, async_done),
        STALL_VERDICT_ACQUIRE => out.write_str(
            "its other waits are met: the window's ACQUIRE semaphore never signalled, or the GPU is still running it",
        ),
        _ => out.write_str("it waits on nothing unmet: the GPU is still running it, or the queue behind an earlier submit"),
    };
}

/// A wait ran out its first limit and goes on: the report of what stalled ([`say_stall`]), and one line for the
/// first, second, fourth, eighth... such wait of the session. Cold.
pub(crate) fn say_waiting(sh: &Shared, b: &mut Backend, lane: Option<Lane>, value: u64) {
    say_stall(sh, b, lane, value);
    let st = &mut b.dev.stall;
    st.waits = st.waits.saturating_add(1);
    if st.waits.is_power_of_two() {
        cx_host::runtime::log::global_always(&alloc::format!(
            "VkBackend: [stall] the GPU has not answered for {} ms -- waiting on, {} ms at most (stall {} this session)",
            sync::WAIT_TIMEOUT_NS / 1_000_000,
            sync::WAIT_TIMEOUT_NS / 1_000_000 * u64::from(sync::WAIT_ROUNDS),
            st.waits
        ));
    }
}

/// The wait [`say_waiting`] named ended after `ms` and the frame goes on; said as often as that line. Cold.
pub(crate) fn say_over(b: &Backend, ms: f64) {
    if b.dev.stall.waits.is_power_of_two() {
        cx_host::runtime::log::global_always(&alloc::format!("VkBackend: [stall] the GPU answered after {ms:.0} ms -- the frame goes on"));
    }
}

/// The report, once a session: a wait on `lane` for `value` ran out its limit; `lane`
/// `None` is the window's acquire. Cold.
pub(crate) fn say_stall(sh: &Shared, b: &mut Backend, lane: Option<Lane>, value: u64) {
    if b.dev.stall.said {
        return;
    }
    b.dev.stall.said = true;
    let done = sync::refresh_lane(sh, b, Lane::Graphics) as i64;
    let has_async = sh.gpu.queues.async_compute.is_some();
    let has_transfer = sh.gpu.queues.transfer.is_some();
    let a_done = if has_async { sync::refresh_lane(sh, b, Lane::Async) as i64 } else { 0 };
    let t_done = if has_transfer { sync::refresh_lane(sh, b, Lane::Transfer) as i64 } else { 0 };
    let t = &b.dev.sync.timeline;
    let mut l = LineBuf::new();
    let _ = write!(l, "VkBackend: [stall] the wait for ");
    let _ = match lane {
        None => l.write_str("the window's next image"),
        Some(Lane::Graphics) => write!(l, "graphics value {value}"),
        Some(Lane::Async) => write!(l, "async value {value}"),
        Some(Lane::Transfer) => write!(l, "transfer value {value}"),
    };
    let _ = write!(l, " timed out. graphics {done}/{} finished", t.submits);
    let _ = if has_async {
        write!(
            l,
            ", async {a_done}/{} (last waits graphics {}, unjoined {}, beside {})",
            t.async_submits, t.async_waits, t.unjoined, t.beside
        )
    } else {
        l.write_str(", no async queue")
    };
    let _ = if has_transfer {
        write!(l, ", transfer {t_done}/{} (join owed {})", t.transfer_submits, t.shipped_join)
    } else {
        l.write_str(", no transfer queue")
    };
    let _ = write!(
        l,
        "; frame {} ends [{},{}], acquire slots waited by [{},{},{}]",
        t.frames, t.frame_ends[0], t.frame_ends[1], t.acquire_waited_by[0], t.acquire_waited_by[1], t.acquire_waited_by[2]
    );
    let held = if b.exec.record.holds() { "a list" } else { "none" };
    let _ = write!(l, ", held {held}, {} present(s)", b.dev.swap.presents);
    cx_host::runtime::log::global_always(l.as_str());

    let st = &b.dev.stall;
    let count = i64::try_from(st.count).unwrap_or(i64::MAX);
    let mut shown = 0usize;
    let mut i = vk_stall_ring_start(count, STALL_RING as i64);
    while i < count && shown < STALL_SHOWN {
        let n = &st.ring[(i as u64 % STALL_RING as u64) as usize];
        i += 1;
        if !vk_stall_note_pending(n.value, n.after, done) {
            continue;
        }
        let mut l = LineBuf::new();
        let _ = if n.value != 0 {
            write!(l, "VkBackend: [stall] submit {}", n.value)
        } else {
            write!(l, "VkBackend: [stall] an off-timeline submit after {}", n.after)
        };
        let _ = write!(
            l,
            " '{}' (acquire {}, async {}, transfer {}) -- ",
            n.name.as_str(),
            n.acquire,
            n.async_wait,
            n.transfer_wait
        );
        if shown == 0 {
            verdict(n, a_done, t_done, &mut l);
        } else {
            let _ = l.write_str("queued behind it");
        }
        cx_host::runtime::log::global_always(l.as_str());
        shown += 1;
    }
    if shown == 0 {
        cx_host::runtime::log::global_always(
            "VkBackend: [stall] no graphics submit is unfinished -- the wait is on another queue or the window",
        );
    }
    crate::device::fault::capture(sh, b, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The verdict names the first unmet wait. Oracles: hand-written notes and counters.
    #[test]
    fn the_verdict_names_the_first_unmet_wait() {
        let both = SubmitNote::new(10, 9, true, 4, 7, "frame");
        let plain = SubmitNote { acquire: false, async_wait: 0, transfer_wait: 0, ..both };
        let cases: [(&SubmitNote, i64, i64, &str, &str); 4] = [
            (&both, 4, 6, "TRANSFER queue has not reached 7 (at 6)", "a submit whose transfer wait is unmet is held by the transfer queue"),
            (&both, 3, 7, "ASYNC queue has not reached 4 (at 3)", "with the transfer wait met, an unmet async wait holds it"),
            (&both, 4, 7, "ACQUIRE", "with both queues' waits met, a submit that waits the acquire names it"),
            (&plain, 0, 0, "waits on nothing unmet", "a submit with no waits is the GPU's own"),
        ];
        for (n, a, t, want, why) in cases {
            let mut s = LineBuf::new();
            verdict(n, a, t, &mut s);
            assert!(s.as_str().contains(want), "{why}: {}", s.as_str());
        }
    }

    #[test]
    fn note_name_is_cut_at_a_char_boundary() {
        let long = "\u{00e9}".repeat(40);
        let n = SubmitNote::new(1, 0, false, 0, 0, &long);
        assert!(n.name.len() <= 48);
        assert!(long.starts_with(n.name.as_str()));
    }

    #[test]
    fn a_stuck_gpu_costs_its_rounds_once() {
        let mut st = StallCheck::new();
        assert_eq!(st.rounds(), 5);
        st.gave_up = true;
        assert_eq!(st.rounds(), 1);
        st.gave_up = false;
        assert_eq!(st.rounds(), 5);
    }

    #[test]
    fn ring_wraps_without_growing() {
        let mut st = StallCheck::new();
        for i in 0..(STALL_RING as i64 + 5) {
            st.ring[(st.count % STALL_RING as u64) as usize] = SubmitNote::new(i, i - 1, false, 0, 0, "x");
            st.count += 1;
        }
        assert_eq!(st.ring[0].value, STALL_RING as i64);
        assert_eq!(vk_stall_ring_start(st.count as i64, STALL_RING as i64), 5);
    }
}
