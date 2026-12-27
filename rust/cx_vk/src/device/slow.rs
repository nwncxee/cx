//! The slow present: a present that held the game thread for [`SLOW_MS`] or more says where the time went, so a pause
//! names the call that made it. The frame's own slow line covers its recording, which ends before the present.
//!
//! Hot path: a present costs a few clock reads and allocates nothing.

use core::fmt::Write;
use cx_core::graphics::vk::backend::vk_ticks_to_ms;
use cx_host::platform::clock::{monotonic_ticks, tick_frequency};

use crate::backend::Backend;
use crate::error::LineBuf;
use crate::types::WaitMs;

/// A present this long, in milliseconds, is said.
pub const SLOW_MS: f64 = 250.0;
/// Every slow present is said up to this many a session, then the ones at a power of two.
const SAID_ALL: u32 = 16;

/// Ticks since the present began, by the call that took them, and the session's slow presents.
#[derive(Clone, Copy, Debug, Default)]
pub struct SlowPresents {
    swap: i64,
    submit: i64,
    show: i64,
    others: i64,
    count: u32,
}

impl SlowPresents {
    /// Nothing noted.
    pub const fn new() -> Self {
        Self { swap: 0, submit: 0, show: 0, others: 0, count: 0 }
    }
}

/// When a present began, and the waits banked until then.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Began {
    at: i64,
    wait: WaitMs,
}

/// One present's milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Parts {
    total: f64,
    swap: f64,
    submit: f64,
    show: f64,
    acquire: f64,
    gpu: f64,
    sleep: f64,
    others: f64,
}

impl Parts {
    /// What no named part covers.
    fn rest(&self) -> f64 {
        (self.total - self.swap - self.submit - self.show - self.acquire - self.gpu - self.sleep - self.others).max(0.0)
    }

    fn line(&self, count: u32, out: &mut LineBuf) {
        let _ = write!(
            out,
            "VkBackend: [slow] a present took {:.0} ms: vkQueuePresentKHR {:.0}, vkQueueSubmit2 {:.0}, swapping in built pipelines {:.0}, the window's next image {:.0}, the GPU {:.0}, the low-latency sleep {:.0}, the threads that present beside it {:.0}, the rest {:.0} (slow present {count} this session)",
            self.total,
            self.show,
            self.submit,
            self.swap,
            self.acquire,
            self.gpu,
            self.sleep,
            self.others,
            self.rest()
        );
    }
}

const fn is_said(count: u32) -> bool {
    count <= SAID_ALL || count.is_power_of_two()
}

/// Ticks a graphics submit spent swapping worker-built pipelines in.
pub(crate) fn note_swap(b: &mut Backend, ticks: i64) {
    b.dev.slow.swap += ticks;
}

/// A graphics submit that asked for the queue at `asked`, had it at `since` and is back from the driver.
pub(crate) fn note_submit(b: &mut Backend, asked: i64, since: i64) {
    b.dev.slow.others += since.saturating_sub(asked);
    b.dev.slow.submit += monotonic_ticks().saturating_sub(since);
}

/// The present call, as [`note_submit`] has the submit.
pub(crate) fn note_show(b: &mut Backend, asked: i64, since: i64) {
    b.dev.slow.others += since.saturating_sub(asked);
    b.dev.slow.show += monotonic_ticks().saturating_sub(since);
}

/// Ticks since `since` that the pacer or the interlude kept the game thread waiting.
pub(crate) fn note_others(b: &mut Backend, since: i64) {
    b.dev.slow.others += monotonic_ticks().saturating_sub(since);
}

/// A present begins: what earlier submits noted is not its own.
pub(crate) fn begin(b: &mut Backend) -> Began {
    b.dev.slow = SlowPresents { count: b.dev.slow.count, ..SlowPresents::new() };
    Began { at: monotonic_ticks(), wait: b.dev.timing.wait }
}

/// The present that began at `began` is over: said when it was slow.
pub(crate) fn end(b: &mut Backend, began: Began) {
    let freq = tick_frequency();
    let total = vk_ticks_to_ms(monotonic_ticks().saturating_sub(began.at), freq);
    if total < SLOW_MS {
        return;
    }
    let (s, wait) = (&mut b.dev.slow, b.dev.timing.wait);
    s.count = s.count.saturating_add(1);
    if !is_said(s.count) {
        return;
    }
    let parts = Parts {
        total,
        swap: vk_ticks_to_ms(s.swap, freq),
        submit: vk_ticks_to_ms(s.submit, freq),
        show: vk_ticks_to_ms(s.show, freq),
        acquire: wait.acquire - began.wait.acquire,
        gpu: wait.gpu - began.wait.gpu,
        sleep: wait.sleep - began.wait.sleep,
        others: vk_ticks_to_ms(s.others, freq),
    };
    let mut l = LineBuf::new();
    parts.line(s.count, &mut l);
    cx_host::runtime::log::global_always(l.as_str());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_each_part_and_what_is_left() {
        let p = Parts { total: 8108.0, swap: 5.0, submit: 40.0, show: 8000.0, acquire: 1.0, gpu: 2.0, sleep: 0.0, others: 10.0 };
        assert!((p.rest() - 50.0).abs() < 1e-9);
        let mut l = LineBuf::new();
        p.line(3, &mut l);
        assert_eq!(
            l.as_str(),
            "VkBackend: [slow] a present took 8108 ms: vkQueuePresentKHR 8000, vkQueueSubmit2 40, swapping in built pipelines 5, the window's next image 1, the GPU 2, the low-latency sleep 0, the threads that present beside it 10, the rest 50 (slow present 3 this session)"
        );
        // parts read off separate clocks may add up to a hair more than the whole
        assert_eq!(Parts { total: 300.0, show: 300.4, ..Parts::default() }.rest(), 0.0);
    }

    #[test]
    fn a_session_of_slow_presents_does_not_fill_the_log() {
        assert!((1..=SAID_ALL).all(is_said));
        assert_eq!((SAID_ALL + 1..=256).filter(|n| is_said(*n)).collect::<alloc::vec::Vec<_>>(), [32, 64, 128, 256]);
    }
}
