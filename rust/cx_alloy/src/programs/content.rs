//! A server's content pairs, built off the game's thread. [`read`] asks the resource chain for a pair on the game's thread
//! and keeps its texts behind a [`Pairs`] handle; [`poll`] queues one of its programs ([`super::worker`]) and, once the
//! compiler has answered, makes its modules into a program of [`super::graphics`].
//!
//! A hosted [`sky`] is built where it is asked for; one that takes over from a sky that draws is a [`super::stage_set`]'s.
//!
//! What was compiled outlives the ask: the program is made again from it after a device is gone. [`clear`] and [`release`]
//! drop it, and a job they overtook finds that nobody waits for it.
//!
//! **Thread:** the game's, but for the job itself. **Locks:** [`CONTENT`] is held alone, never while a text is read or
//! compiled.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use cx_core::alloy::shader::pairs::{self, Names, NoProgram, Pair, Read, Sky, Variant};
use cx_core::alloy::shader::Log;
use cx_core::alloy::shader::content::Param;
use cx_core::alloy::shader::program::DeviceOpts;
use cx_core::alloy::shader::surfaces::Surfaces;
use cx_host::platform::sync::SpinMutex;

use super::build::{Compiler, Module};
use super::graphics::{self, Got, Handle, Made, cut::Whole};
use super::source::{self as chain, HostLog, with_chain};
use super::worker::{self, Job, Rank};
use crate::device::PassDevice;

/// A pair held here; 0 is none.
pub type Pairs = u64;

/// What one of a pair's programs came to.
#[derive(Clone)]
enum Outcome {
    /// Job `.0` is on its way.
    Waiting(u64),
    Built(Arc<(Made, Vec<Module>)>),
    Refused(Refusal),
}

/// Why there is no program.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refusal {
    pub why: String,
    /// The images of its native halves cannot be bound: those stages stand down.
    pub units: bool,
}

struct Held {
    /// What the shim numbers it.
    feat: u32,
    pair: Arc<Pair>,
    /// By what was asked for and whether its blocks are `scalar`: a module reads one layout.
    made: BTreeMap<(Variant, bool), Outcome>,
}

/// Every pair held.
pub struct ContentState {
    /// The last pair or job numbered.
    serial: u64,
    pairs: BTreeMap<Pairs, Held>,
}

impl ContentState {
    fn number(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    fn outcome(&mut self, pair: Pairs, v: Variant, device: DeviceOpts) -> Option<&mut Outcome> {
        self.pairs.get_mut(&pair)?.made.get_mut(&(v, device.scalar_blocks))
    }
}

/// The lifetime owner.
static CONTENT: SpinMutex<ContentState> = SpinMutex::new(ContentState { serial: 0, pairs: BTreeMap::new() });

/// Reads content pair `n`, which the shim numbers `feat`: a handle of it, the caller's to [`release`], and what its halves
/// are; or no handle and what stands in its place. `host` off leaves its regions at their stubs.
pub fn read(feat: u32, n: Names, host: bool) -> (Pairs, Result<Arc<Pair>, Read>) {
    let sizes = chain::sizes();
    let pair = match with_chain(false, |c| pairs::read(n, host, &sizes, c, &mut HostLog)) {
        Read::Pair(p) => Arc::new(p),
        other => return (0, Err(other)),
    };
    let mut s = CONTENT.lock();
    let id = s.number();
    s.pairs.insert(id, Held { feat, pair: pair.clone(), made: BTreeMap::new() });
    drop(s);
    (id, Ok(pair))
}

/// Pair `pair`'s texts; `None` for one that is not held.
pub fn texts(pair: Pairs) -> Option<Arc<Pair>> {
    CONTENT.lock().pairs.get(&pair).map(|h| h.pair.clone())
}

struct Build {
    ticket: u64,
    of: Pairs,
    variant: Variant,
    label: String,
    pair: Arc<Pair>,
    images: String,
    device: DeviceOpts,
}

impl Build {
    fn wanted(&self) -> bool {
        matches!(CONTENT.lock().outcome(self.of, self.variant, self.device), Some(Outcome::Waiting(t)) if *t == self.ticket)
    }

    fn make(&self, with: &dyn Compiler) -> Outcome {
        let refused = |why, units| Outcome::Refused(Refusal { why, units });
        let (pair, v) = (&self.pair, self.variant);
        match pairs::translate(&pair.vs, &pair.fs, v, Surfaces::Any, &self.images, self.device) {
            Err(NoProgram(why)) => refused(why, true),
            Ok(t) => match graphics::compile(&self.label, t, v.deferred(), with) {
                Ok(mut built) => {
                    built.0.whole = v.deferred().then(|| Whole::Pair(pair.clone(), v, self.images.clone()));
                    Outcome::Built(Arc::new(built))
                }
                Err(why) => refused(why, false),
            },
        }
    }
}

impl Job for Build {
    fn run(self: Box<Self>, with: &dyn Compiler) {
        if !self.wanted() {
            return;
        }
        let end = self.make(with);
        if let Some(o) = CONTENT.lock().outcome(self.of, self.variant, self.device)
            && matches!(o, Outcome::Waiting(t) if *t == self.ticket)
        {
            *o = end;
        }
    }
}

/// Where one of a pair's programs stands.
#[derive(Debug, PartialEq, Eq)]
pub enum Polled {
    /// No such pair, or nobody has asked for the program and this did not either.
    Unasked,
    Waiting,
    /// It is compiled; the program, which is the caller's to free, where there was a device to make it on.
    Ready(Handle),
    Refused(Refusal),
}

/// Pair `pair`'s `v` program on `dev`, or how far it has come without one. The first ask queues it, unless `peek`; `images` are
/// those its native halves declare then.
pub fn poll(
    dev: Option<&impl PassDevice>,
    pair: Pairs,
    v: Variant,
    images: &str,
    device: DeviceOpts,
    peek: bool,
) -> Polled {
    if !chain::on_game_thread() {
        return Polled::Unasked;
    }
    worker::help();
    let job = {
        let mut s = CONTENT.lock();
        let have = s.pairs.get(&pair).map(|h| h.made.get(&(v, device.scalar_blocks)).cloned());
        match have {
            None => return Polled::Unasked,
            Some(Some(Outcome::Waiting(_))) => return Polled::Waiting,
            Some(Some(Outcome::Refused(r))) => return Polled::Refused(r),
            Some(Some(Outcome::Built(b))) => {
                drop(s);
                return made(dev, &b);
            }
            Some(None) if peek => return Polled::Unasked,
            Some(None) => {}
        }
        let ticket = s.number();
        let Some(h) = s.pairs.get_mut(&pair) else { return Polled::Unasked };
        h.made.insert((v, device.scalar_blocks), Outcome::Waiting(ticket));
        let (label, pair_text) = (format!("content {} {v:?}", h.feat), h.pair.clone());
        Box::new(Build { ticket, of: pair, variant: v, label, pair: pair_text, images: images.into(), device })
    };
    // what a part on screen waits for goes ahead of the depth and shadow twins
    worker::push(job, if v.on_screen() { Rank::First } else { Rank::Then });
    Polled::Waiting
}

fn made(dev: Option<&impl PassDevice>, built: &(Made, Vec<Module>)) -> Polled {
    let Some(dev) = dev else { return Polled::Ready(0) };
    match graphics::adopt(dev, &built.0, &built.1) {
        // the device has said why
        0 => Polled::Refused(Refusal::default()),
        h => Polled::Ready(h),
    }
}

/// Drops pair `pair` and all that was compiled of it; the programs made are their holder's.
pub fn release(pair: Pairs) {
    let gone = CONTENT.lock().pairs.remove(&pair);
    drop(gone);
}

/// Drops all that was compiled, and what is on its way: the next ask starts again from the pairs' texts.
pub fn clear() {
    let mut s = CONTENT.lock();
    let gone: Vec<_> = s.pairs.values_mut().map(|h| core::mem::take(&mut h.made)).collect();
    drop(s);
    drop(gone);
}

/// Whether sky pair `n` can be compiled here; said when a half is not in the resource chain.
pub fn sky_there(n: Names) -> bool {
    with_chain(false, |c| pairs::sky_stages(n, c, &mut HostLog)).is_some()
}

/// Sky pair `n` as it is compiled; `None` as [`sky_there`].
pub fn sky_text(n: Names) -> Option<Sky> {
    let sizes = chain::sizes();
    with_chain(false, |c| pairs::sky(n, &sizes, c, &mut HostLog))
}

/// Sky pair `n`'s program on `dev`, `images` those its native halves declare, with the `.mtr` parameters its uniforms carry;
/// `None` as [`sky_there`]. A refusal is said.
pub fn sky(
    dev: &impl PassDevice,
    n: Names,
    images: &str,
    device: DeviceOpts,
    with: &dyn Compiler,
) -> Option<(Got, Vec<Param>)> {
    let s = sky_text(n)?;
    let label = format!("sky {}/{}", n.vs, n.fs);
    let got = match pairs::sky_translate(&s, images, device) {
        Ok(t) => graphics::of_program(dev, &label, t, with),
        Err(NoProgram(why)) => {
            HostLog.always(&format!("AlloyRenderer: the Vulkan {label} program did not translate -- {why}"));
            Got::default()
        }
    };
    Some((got, s.params))
}

#[cfg(all(test, not(miri)))]
pub(super) mod tests;
