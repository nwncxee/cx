//! The programs that fill the G-buffer, cut for what lies on a frame's surfaces ([`Surfaces`]). A cut is made from the text of
//! the program it is cut of, off the game's thread, the first time a frame could draw with it ([`poll`]). That program draws
//! until then, and for good where the cut does not build.
//!
//! A cut not yet taken goes with its program: one that was freed, for an override that changed or with its device, leaves a
//! job that finds nobody waiting.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use cx_core::alloy::shader::pairs::{self, NoProgram, Pair};
use cx_core::alloy::shader::program::{self, DeviceOpts, Key, ResolvedText, Variant};
use cx_core::alloy::shader::surfaces::Surfaces;
use cx_core::graphics::vk::glsl::GlslProgramOut;

use super::super::build::{Compiler, Module};
use super::super::content::{Polled, Refusal};
use super::super::source as chain;
use super::super::worker::{self, Job, Rank};
use super::{GRAPHICS, GraphicsState, Handle, Made, adopt, compile};
use crate::device::PassDevice;

/// The text a program's cuts are made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whole {
    /// A program of the table's: its stages as GL would compile them.
    Stock(Key, Arc<ResolvedText>),
    /// A server's pair, which of its programs, and the images its native halves declare.
    Pair(Arc<Pair>, pairs::Variant, String),
}

impl Whole {
    /// The text of program `key`, where there is a cut of it.
    pub(super) fn of(key: Key, text: ResolvedText) -> Option<Self> {
        let cut = key.variant == Variant::PLAIN && Surfaces::CUTS.iter().any(|&on| key.id.takes(on));
        cut.then(|| Self::Stock(key, Arc::new(text)))
    }

    fn takes(&self, on: Surfaces) -> bool {
        match self {
            Self::Stock(key, _) => key.id.takes(on),
            Self::Pair(_, v, _) => v.takes(on),
        }
    }

    /// Its cut for `on` as Vulkan GLSL.
    fn cut(&self, on: Surfaces, device: DeviceOpts) -> Result<GlslProgramOut, NoProgram> {
        match self {
            Self::Stock(key, text) => {
                let key = Key { variant: Variant { on, ..key.variant }, ..*key };
                let mut cut = ResolvedText::clone(text);
                cut.fs = on.cut(&cut.fs);
                Ok(program::translate(key, &cut, device))
            }
            Self::Pair(p, v, images) => pairs::translate(&p.vs, &p.fs, *v, on, images, device),
        }
    }
}

/// How far one of a program's cuts has come.
#[derive(Debug, Default)]
pub(super) enum At {
    #[default]
    Unasked,
    Waiting,
    Built(Box<(Made, Vec<Module>)>),
    Refused(String),
    /// Whoever asked has it.
    Taken,
}

/// A program's cuts, by their place in [`Surfaces::CUTS`].
pub(super) type Cuts = [At; Surfaces::CUTS.len()];

impl GraphicsState {
    /// Where the cut for `on` of program `h` stands, and the text it is made from; `None` where there is no such cut or no such
    /// program.
    fn cut(&mut self, device: usize, h: Handle, on: Surfaces) -> Option<(&mut At, &str, &Whole)> {
        let at = self.at(device, h)?;
        let held = self.held[at].as_mut()?;
        let whole = held.made.whole.as_ref().filter(|w| w.takes(on))?;
        let n = Surfaces::CUTS.iter().position(|&c| c == on)?;
        Some((&mut held.cuts[n], &held.made.label, whole))
    }
}

struct Build {
    dev: usize,
    of: Handle,
    on: Surfaces,
    label: String,
    whole: Whole,
    device: DeviceOpts,
}

impl Build {
    fn make(&self, with: &dyn Compiler) -> Result<(Made, Vec<Module>), String> {
        let t = self.whole.cut(self.on, self.device).map_err(|NoProgram(why)| why)?;
        compile(&self.label, t, true, with)
    }
}

impl Job for Build {
    fn run(self: Box<Self>, with: &dyn Compiler) {
        if GRAPHICS.lock().cut(self.dev, self.of, self.on).is_none() {
            return;
        }
        let end = match self.make(with) {
            Ok(built) => At::Built(Box::new(built)),
            Err(why) => At::Refused(why),
        };
        if let Some((at, ..)) = GRAPHICS.lock().cut(self.dev, self.of, self.on) {
            *at = end;
        }
    }
}

/// Program `h` cut for frames of surfaces `on`, or how far that has come. The first ask queues it, translated as `device` says
/// `h` was; it is given once, and is the caller's to free.
pub fn poll(dev: &impl PassDevice, h: Handle, on: Surfaces, device: DeviceOpts) -> Polled {
    if !chain::on_game_thread() {
        return Polled::Unasked;
    }
    worker::help();
    let mut s = GRAPHICS.lock();
    let Some((at, label, whole)) = s.cut(dev.key(), h, on) else { return Polled::Unasked };
    match at {
        At::Unasked => {
            let label = format!("{label} {on:?}");
            let job = Box::new(Build { dev: dev.key(), of: h, on, label, whole: whole.clone(), device });
            *at = At::Waiting;
            drop(s);
            worker::push(job, Rank::Then);
            Polled::Waiting
        }
        At::Waiting => Polled::Waiting,
        At::Refused(why) => Polled::Refused(Refusal { why: why.clone(), units: false }),
        At::Taken => Polled::Unasked,
        At::Built(_) => {
            let At::Built(built) = core::mem::replace(at, At::Taken) else { return Polled::Unasked };
            drop(s);
            match adopt(dev, &built.0, &built.1) {
                // the device has said why
                0 => Polled::Refused(Refusal::default()),
                cut => Polled::Ready(cut),
            }
        }
    }
}

#[cfg(all(test, not(miri)))]
mod tests;
