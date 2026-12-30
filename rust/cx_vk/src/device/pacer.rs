//! The thread that shows frame generation's pairs. The present ([`crate::device::present`]) draws and queues both window
//! images, the made frame and the real one after it, and hands them over here ([`hand`]); the game thread goes on to its
//! next frame while this one waits for the GPU, presents the made frame when it is ready and the real one half a real
//! frame later (`cx_core::graphics::vk::backend::pacing`). So the two are evenly spread whether or not the window waits
//! for the blank.
//!
//! The pairs go out on a queue beside the graphics one where the device has one to spare
//! ([`crate::device::open::Queues::present`]), as does every other frame of their chain ([`present::SwapState::queue`]).
//! The queues and the swapchain take one caller at a time: every call on them holds [`Shared::graphics`], and whoever takes
//! the chain, the surface or the device's work away first empties this queue ([`drain`]). It starts with the first pair and
//! ends when the device closes.
//!
//! On Windows a present here may block until the game thread answers the window, so the game thread waits for this one only
//! in ways that do (`cx_host::platform::window_wait`).

use alloc::sync::Arc;
use arrayvec::ArrayVec;
use ash::vk;
use core::sync::atomic::{AtomicBool, Ordering};
use cx_core::graphics::vk::backend::{
    vk_pace_interval, vk_pace_made, vk_pace_real, vk_present_result_action, PRESENT_RESULT_FAULT, PRESENT_RESULT_OK,
};
use cx_host::platform::clock::{monotonic_ticks, tick_frequency, Sleeper};
use cx_host::platform::thread::{Joinable, OsMutex, Wake, Worker};
use cx_host::platform::window_wait::WindowMutex;

use crate::backend::{Backend, Shared};
use crate::device::sync::Lane;
use crate::device::present;

/// Pairs waiting or being shown: the one on its way to the window, and the one the GPU draws meanwhile.
const DEPTH: usize = 2;

/// The longest time between two real frames, as a share of a second, that is averaged. The gap a load leaves starts the
/// average over, and at fewer than ten frames a second even spacing shows nothing.
const LONGEST_PER_S: i64 = 10;

/// How long one wait for the GPU lasts before the thread looks whether it is hurried.
const LOOK_NS: u64 = 20_000_000;

/// One window image, drawn and queued, still to be presented.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shown {
    pub image: u32,
    /// What its submit signals and its present waits.
    pub ready: vk::Semaphore,
    /// The latency present id, between whose markers it is presented; 0 for none.
    pub present_id: u64,
}

/// A frame's two images, or the one of them the window had an image for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pair {
    pub chain: vk::SwapchainKHR,
    /// Where both are presented: the spare queue, or the graphics one.
    pub queue: vk::Queue,
    pub made: Option<Shown>,
    pub real: Option<Shown>,
    /// The graphics value the first image's submit signals.
    pub stamp: u64,
}

/// What the presents made since the last ask came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Outcomes {
    /// The window went out of date or no longer fits its images.
    pub stale: bool,
    /// The first result no window change explains.
    pub fault: Option<vk::Result>,
}

impl Outcomes {
    fn note(&mut self, r: vk::Result) {
        match vk_present_result_action(r.as_raw()) {
            PRESENT_RESULT_OK => {}
            PRESENT_RESULT_FAULT => self.fault = self.fault.or(Some(r)),
            _ => self.stale = true,
        }
    }
}

#[derive(Default)]
struct Line {
    waiting: ArrayVec<Pair, DEPTH>,
    /// A pair was taken off `waiting` and is not out yet.
    showing: bool,
    quit: bool,
    outcomes: Outcomes,
}

impl Line {
    fn len(&self) -> usize {
        self.waiting.len() + usize::from(self.showing)
    }
}

/// What the game thread and the pacer's share.
struct Pacer {
    dev: ash::Device,
    swapchain: ash::khr::swapchain::Device,
    markers: Option<ash::nv::low_latency2::Device>,
    timeline: vk::Semaphore,
    graphics: Arc<WindowMutex<()>>,
    line: OsMutex<Line>,
    /// Whoever empties the line waits for no more than the window: nothing is timed.
    hurry: AtomicBool,
    /// A pair was handed over, or the thread should end.
    work: Wake,
    /// A pair is out.
    out: Wake,
}

/// The pacing's memory, the thread's own.
#[derive(Default)]
struct Pace {
    /// When the last pair was ready and its real frame went out, and the average time between real frames.
    ready: i64,
    real: i64,
    interval: i64,
}

impl Worker for Pacer {
    fn run(&self) {
        let (sleeper, mut pace) = (Sleeper::new(), Pace::default());
        while let Some(p) = self.next() {
            self.show(&p, &mut pace, &sleeper);
            self.line.lock().showing = false;
            self.out.post();
        }
    }
}

impl Pacer {
    /// The next pair, waited for; `None` when the thread should end.
    fn next(&self) -> Option<Pair> {
        loop {
            {
                let mut l = self.line.lock();
                if let Some(p) = l.waiting.pop_at(0) {
                    l.showing = true;
                    return Some(p);
                }
                if l.quit {
                    return None;
                }
            }
            self.work.wait(1000);
        }
    }

    fn hurried(&self) -> bool {
        self.hurry.load(Ordering::Acquire)
    }

    fn show(&self, p: &Pair, pace: &mut Pace, sleeper: &Sleeper) {
        let held = !self.hurried() && self.drawn(p.stamp);
        if !held && !self.wait_drawn(p.stamp) {
            return;
        }
        let now = monotonic_ticks();
        pace.interval = vk_pace_interval(pace.interval, now - pace.ready, tick_frequency() / LONGEST_PER_S, held);
        pace.ready = now;
        let mut at = now;
        if let Some(s) = &p.made {
            at = vk_pace_made(now, pace.real, pace.interval);
            self.until(at, sleeper);
            self.present(p, s);
            at = vk_pace_real(at, pace.interval, self.behind());
        }
        if let Some(s) = &p.real {
            self.until(at, sleeper);
            self.mark(p.chain, vk::LatencyMarkerNV::PRESENT_START, s.present_id);
            self.present(p, s);
            self.mark(p.chain, vk::LatencyMarkerNV::PRESENT_END, s.present_id);
        }
        pace.real = at;
    }

    fn until(&self, at: i64, sleeper: &Sleeper) {
        if !self.hurried() {
            sleeper.until(at);
        }
    }

    /// Waits until the GPU has drawn the image whose submit signals `stamp`; not at all when hurried, since the present
    /// waits on the GPU for itself. False when the device is lost.
    fn wait_drawn(&self, stamp: u64) -> bool {
        let (sems, values) = ([self.timeline], [stamp]);
        let wi = vk::SemaphoreWaitInfo::default().semaphores(&sems).values(&values);
        while !self.hurried() {
            // SAFETY: `wi` points at one live timeline semaphore and its value, both alive across the call; the device
            // outlives the thread (`stop` joins it first).
            match unsafe { self.dev.wait_semaphores(&wi, LOOK_NS) } {
                Ok(()) => return true,
                Err(vk::Result::TIMEOUT) => {}
                Err(r) => {
                    self.line.lock().outcomes.note(r);
                    return r != vk::Result::ERROR_DEVICE_LOST;
                }
            }
        }
        true
    }

    /// Is the next pair drawn already?
    fn behind(&self) -> bool {
        let Some(stamp) = self.line.lock().waiting.first().map(|p| p.stamp) else { return false };
        self.drawn(stamp)
    }

    /// Has the GPU drawn the image whose submit signals `stamp`?
    fn drawn(&self, stamp: u64) -> bool {
        // SAFETY: a live timeline semaphore of this device, as in `wait_drawn`.
        unsafe { self.dev.get_semaphore_counter_value(self.timeline) }.is_ok_and(|v| v >= stamp)
    }

    fn mark(&self, chain: vk::SwapchainKHR, marker: vk::LatencyMarkerNV, present_id: u64) {
        if let Some(nv) = self.markers.as_ref().filter(|_| present_id != 0) {
            let info = vk::SetLatencyMarkerInfoNV::default().present_id(present_id).marker(marker);
            let _one = self.graphics.lock_off_window();
            // SAFETY: `chain` lives while the pair does (`drain`), and only an armed one is given an id; `info` lives
            // across the call.
            unsafe { nv.set_latency_marker(chain, &info) };
        }
    }

    fn present(&self, p: &Pair, s: &Shown) {
        let r = {
            let _one = self.graphics.lock_off_window();
            // SAFETY: the lock makes this the queue's and the chain's only caller; both outlive the pair (`drain`).
            unsafe { present::queue_image(&self.swapchain, p.queue, p.chain, s) }
        };
        if r != vk::Result::SUCCESS {
            self.line.lock().outcomes.note(r);
        }
    }
}

/// The game thread's side.
#[derive(Default)]
pub struct PacerState {
    pacer: Option<Arc<Pacer>>,
    thread: Option<Joinable>,
}

/// The thread runs, started on the first ask. False when it cannot.
pub(crate) fn start(sh: &Shared, b: &mut Backend) -> bool {
    if b.dev.pacer.pacer.is_some() {
        return true;
    }
    let Some(swapchain) = sh.gpu.ext.swapchain.clone() else { return false };
    let p = Arc::new(Pacer {
        dev: sh.gpu.device.clone(),
        swapchain,
        markers: sh.gpu.ext.low_latency2.clone(),
        timeline: b.dev.sync.sems[Lane::Graphics.index()],
        graphics: sh.graphics.clone(),
        line: OsMutex::new(Line::default()),
        hurry: AtomicBool::new(false),
        work: Wake::new(),
        out: Wake::new(),
    });
    p.work.init();
    p.out.init();
    let Some(t) = Joinable::spawn_worker(b"cx-pacer\0", p.clone()) else { return false };
    b.dev.pacer = PacerState { pacer: Some(p), thread: Some(t) };
    true
}

/// Pairs are still to be shown.
pub(crate) fn busy(b: &Backend) -> bool {
    b.dev.pacer.pacer.as_ref().is_some_and(|p| p.line.lock().len() > 0)
}

/// Waits until fewer than `n` pairs are still to be shown.
fn wait_below(p: &Pacer, n: usize) {
    while p.line.lock().len() >= n {
        p.out.wait_answering(10);
    }
}

/// Waits for room to [`hand`] a pair over.
pub(crate) fn wait_room(b: &Backend) {
    if let Some(p) = &b.dev.pacer.pacer {
        wait_below(p, DEPTH);
    }
}

/// Waits up to `ms` for a pair to go out.
pub(crate) fn wait_out(b: &Backend, ms: u32) {
    if let Some(p) = &b.dev.pacer.pacer {
        p.out.wait_answering(ms);
    }
}

/// Every pair handed over is out, each at its time: what is presented next follows them.
pub(crate) fn settle(b: &Backend) {
    if let Some(p) = &b.dev.pacer.pacer {
        wait_below(p, 1);
    }
}

/// Every pair handed over is out, as fast as the window takes them, and the thread touches neither the queue nor the
/// chain until the next [`hand`].
pub(crate) fn drain(b: &Backend) {
    if let Some(p) = &b.dev.pacer.pacer {
        p.hurry.store(true, Ordering::Release);
        wait_below(p, 1);
        p.hurry.store(false, Ordering::Release);
    }
}

/// Gives the thread a pair to show. Call after [`wait_room`].
pub(crate) fn hand(b: &Backend, pair: Pair) {
    if let Some(p) = &b.dev.pacer.pacer {
        wait_below(p, DEPTH);
        p.line.lock().waiting.push(pair);
        p.work.post();
    }
}

/// What the presents since the last ask came to.
pub(crate) fn collect(b: &Backend) -> Outcomes {
    b.dev.pacer.pacer.as_ref().map(|p| core::mem::take(&mut p.line.lock().outcomes)).unwrap_or_default()
}

/// Shows what is left and ends the thread. Close, before the device idles.
pub(crate) fn stop(b: &mut Backend) {
    drain(b);
    let s = core::mem::take(&mut b.dev.pacer);
    if let Some(p) = &s.pacer {
        p.line.lock().quit = true;
        p.work.post();
    }
    if let Some(t) = s.thread {
        t.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_is_kept_over_a_stale_window_and_the_first_one_stands() {
        let mut o = Outcomes::default();
        o.note(vk::Result::SUCCESS);
        assert_eq!(o, Outcomes::default());
        o.note(vk::Result::SUBOPTIMAL_KHR);
        assert_eq!(o, Outcomes { stale: true, fault: None });
        o.note(vk::Result::ERROR_SURFACE_LOST_KHR);
        o.note(vk::Result::ERROR_DEVICE_LOST);
        o.note(vk::Result::ERROR_OUT_OF_DATE_KHR);
        assert_eq!(o, Outcomes { stale: true, fault: Some(vk::Result::ERROR_SURFACE_LOST_KHR) });
    }

    #[test]
    fn a_pair_being_shown_still_takes_its_place() {
        let pair = Pair { chain: vk::SwapchainKHR::null(), queue: vk::Queue::null(), made: None, real: None, stamp: 1 };
        let mut l = Line::default();
        l.waiting.push(pair);
        l.waiting.push(pair);
        assert_eq!(l.len(), DEPTH);
        l.waiting.pop_at(0);
        l.showing = true;
        assert_eq!(l.len(), DEPTH);
        l.showing = false;
        assert_eq!(l.len(), 1);
    }
}
