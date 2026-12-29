//! What a native stage runs, built as one set off the game's thread: its passes, or the program of the sky it draws. For a
//! stage that takes over from something that still draws, so it comes whole or not at all.
//!
//! [`poll`] takes a set on. Its texts are read on the game's thread, one a poll, since the resource chain answers no other. A
//! worker ([`super::worker`]) compiles them, as many side by side as the machine is good for. The device's own workers make
//! the pipelines, all asked for at once. A wrapper's override that does not build gives way to the shipped one, as in
//! [`stage_pass::load`]. How far a set has come is read off its parts, so what a job cut short left is queued again.
//!
//! **Thread:** the game's, but for the job. **Locks:** [`SETS`] is held alone, never while a text is read or compiled or the
//! device is asked for anything.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::collections::btree_map::Entry;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use cx_core::alloy::shader::Log;
use cx_core::alloy::shader::content::Param;
use cx_core::alloy::shader::pairs::{self, Names, NoProgram, Sky};
use cx_core::alloy::shader::program::DeviceOpts;
use cx_core::graphics::vk::glsl::GlslProgramOut;
use cx_host::platform::sync::SpinMutex;
use cx_vk::error::Refusal;

use super::build::{Compiler, Module};
use super::graphics::{self, Handle};
use super::source::{self as chain, HostLog};
use super::worker::{self, Job, Rank};
use super::{content, stage_pass};
use crate::device::PassDevice;

/// A set held here; 0 is none.
pub type Set = u64;

/// What a set is compiled with.
#[derive(Clone, Copy)]
pub struct By {
    pub device: DeviceOpts,
    /// The machine's.
    pub cpus: usize,
    /// The threads beside the worker share it, which the one a job is handed does not allow.
    pub with: &'static (dyn Compiler + Sync),
}

/// Where a part's texts come from.
enum Of {
    /// The pass of file `.0`.
    Pass(String),
    /// The sky pair of these [`Names`].
    Sky { vs: String, fs: String, native: (bool, bool), cover: bool },
}

enum Text {
    /// A pass in the wrapper's override (`.0`), or in the shipped one.
    Pass(bool, String),
    Sky(Sky),
}

/// A text compiled, for the device to make.
enum Built {
    /// `.0` as in [`Text::Pass`].
    Pass(bool, Vec<u8>, stage_pass::Made),
    Sky(graphics::Made, Vec<Module>, Vec<Param>),
}

/// A part the device has made, the holder's to free.
#[derive(Debug, PartialEq)]
pub enum Made {
    Pass(stage_pass::Made),
    /// The program, and the `.mtr` parameters its uniforms carry.
    Sky(Handle, Vec<Param>),
}

/// What a part waits for, the furthest behind last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Needs {
    Nothing,
    /// The device.
    Making,
    /// A worker.
    Compiling,
    /// The resource chain.
    Reading,
    /// A text that builds, and there is none left.
    Gone,
}

struct Part {
    of: Of,
    /// Its name in the log.
    label: String,
    /// The texts not read yet: a pass has two, the wrapper's override first.
    left: u32,
    text: Option<Text>,
    built: Option<Built>,
    made: Option<Made>,
}

impl Part {
    fn new(of: Of, label: String) -> Self {
        let left = if matches!(of, Of::Pass(_)) { 2 } else { 1 };
        Self { of, label, left, text: None, built: None, made: None }
    }

    const fn needs(&self) -> Needs {
        match self {
            Self { made: Some(_), .. } => Needs::Nothing,
            Self { built: Some(_), .. } => Needs::Making,
            Self { text: Some(_), .. } => Needs::Compiling,
            Self { left: 0, .. } => Needs::Gone,
            _ => Needs::Reading,
        }
    }

    /// Reads its next text, passing over an override that is not there. A sky that is not there is said.
    fn read(&mut self) {
        while self.text.is_none() && self.left > 0 {
            self.left -= 1;
            self.text = match &self.of {
                Of::Pass(resref) => {
                    let over = self.left > 0;
                    stage_pass::read(resref, &self.label, over, &mut HostLog).map(|t| Text::Pass(over, t))
                }
                Of::Sky { vs, fs, native, cover } => {
                    content::sky_text(Names { vs, fs, native: *native, cover: *cover }).map(Text::Sky)
                }
            };
        }
    }

    /// Asks the device for what was compiled, which says itself why it refuses. Its answer while it is to be asked again.
    fn make(&mut self, dev: &impl PassDevice) -> Option<Refusal> {
        self.made = match self.built.take() {
            Some(Built::Pass(over, spirv, made)) => match dev.compute_ahead(&spirv, &self.label) {
                Ok(pipe) => Some(Made::Pass(stage_pass::Made { pipe, ..made })),
                Err(why) if why.ask_again() => {
                    self.built = Some(Built::Pass(over, spirv, made));
                    return Some(why);
                }
                Err(_) => {
                    if over {
                        stage_pass::say_lost(&self.label, &mut HostLog);
                    }
                    None
                }
            },
            Some(Built::Sky(made, modules, params)) => {
                Some(graphics::adopt(dev, &made, &modules)).filter(|&h| h != 0).map(|h| Made::Sky(h, params))
            }
            None => None,
        };
        None
    }
}

/// What `text` compiles to, `images` those its stage declares; `None`, said under `label`, when it does not. Any thread.
fn compile(label: &str, text: &Text, images: &str, by: &By) -> Option<Built> {
    match text {
        Text::Pass(over, text) => {
            let images = pairs::images(images);
            let made = stage_pass::module(label, &images, *over, text, by.device, by.with, &mut HostLog);
            made.map(|(spirv, made)| Built::Pass(*over, spirv, made))
        }
        Text::Sky(s) => {
            let t = pairs::sky_translate(s, images, by.device);
            let t = t.unwrap_or_else(|NoProgram(why)| GlslProgramOut { error: Some(why), ..GlslProgramOut::default() });
            let made = graphics::compile(label, t, true, by.with).map_err(|why| HostLog.always(&why));
            made.ok().map(|(made, modules)| Built::Sky(made, modules, s.params.clone()))
        }
    }
}

struct Held {
    parts: Vec<Part>,
    /// The images the stage declares ([`pairs::images`]).
    images: String,
    by: By,
    /// A job has the texts read.
    out: bool,
    /// The device has been asked for every part once.
    asked: bool,
}

/// Where a set stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polled {
    /// Nobody holds it: its device has gone.
    Unasked,
    Waiting,
    /// The same with nothing on its way: what is missing was refused, and the device tries it again later.
    Later,
    /// All of it is made, for [`take`].
    Ready,
    /// A part was refused, which has been said, and nothing of the set is left.
    Refused,
}

impl Held {
    fn needs(&self) -> Needs {
        self.parts.iter().map(Part::needs).max().unwrap_or(Needs::Nothing)
    }

    /// Goes as far as it can without waiting for a worker. One text is read, or `all`.
    fn step(&mut self, dev: &impl PassDevice, all: bool) -> Polled {
        loop {
            match self.needs() {
                Needs::Nothing => return Polled::Ready,
                Needs::Making => match self.make(dev) {
                    Some(Refusal::Later) => return Polled::Later,
                    Some(_) => return Polled::Waiting,
                    None => {}
                },
                Needs::Compiling => return Polled::Waiting,
                Needs::Reading => {
                    if let Some(p) = self.parts.iter_mut().find(|p| p.needs() == Needs::Reading) {
                        p.read();
                    }
                    if !all && self.needs() == Needs::Reading {
                        return Polled::Waiting;
                    }
                }
                Needs::Gone => {
                    self.free(dev);
                    return Polled::Refused;
                }
            }
        }
    }

    /// Asks the device for what is compiled: all of it the first time, so that it is built side by side, and then up to the
    /// first part still on its way, since an ask reads the whole module. The device's answer for that part, or, with none on its
    /// way, for one it tries again later.
    fn make(&mut self, dev: &impl PassDevice) -> Option<Refusal> {
        let first = !core::mem::replace(&mut self.asked, true);
        let mut waits = None;
        for p in self.parts.iter_mut().filter(|p| p.needs() == Needs::Making) {
            match p.make(dev) {
                Some(Refusal::NotYet) => {
                    waits = Some(Refusal::NotYet);
                    if !first {
                        break;
                    }
                }
                why => waits = waits.or(why),
            }
        }
        waits
    }

    /// The job that compiles the texts read.
    fn job(&mut self, of: Set) -> Build {
        self.out = true;
        let read = self.parts.iter_mut().enumerate().filter(|(_, p)| p.needs() == Needs::Compiling);
        let work = read.map(|(at, p)| Work { at, label: p.label.clone(), text: p.text.take(), built: None }).collect();
        Build { of, work, images: self.images.clone(), by: self.by }
    }

    /// Frees what was made and not taken.
    fn free(&mut self, dev: &impl PassDevice) {
        for made in self.parts.iter_mut().filter_map(|p| p.made.take()) {
            match made {
                Made::Pass(m) => dev.drop_pipeline(m.pipe),
                Made::Sky(h, _) => {
                    graphics::free(dev, h);
                }
            }
        }
    }
}

/// Every set held.
pub struct SetState {
    /// The last set numbered.
    serial: Set,
    held: BTreeMap<Set, Held>,
}

/// The lifetime owner.
static SETS: SpinMutex<SetState> = SpinMutex::new(SetState { serial: 0, held: BTreeMap::new() });

/// One text of a job.
struct Work {
    /// Its part's place in the set.
    at: usize,
    label: String,
    /// `None` once it is compiled.
    text: Option<Text>,
    built: Option<Built>,
}

struct Build {
    of: Set,
    work: Vec<Work>,
    images: String,
    by: By,
}

impl Build {
    /// Compiles its texts while `going` says so; one it did not come to goes back as it was.
    fn over(mut self, going: &(dyn Fn() -> bool + Sync)) {
        let done = SpinMutex::new(Vec::with_capacity(self.work.len()));
        worker::each(self.work.len(), self.by.cpus, going, &|i| {
            let w = &self.work[i];
            let built = w.text.as_ref().and_then(|t| compile(&w.label, t, &self.images, &self.by));
            done.lock().push((i, built));
        });
        for (i, built) in done.into_inner() {
            (self.work[i].text, self.work[i].built) = (None, built);
        }
        // a set dropped meanwhile wants none of it
        if let Some(h) = SETS.lock().held.get_mut(&self.of) {
            h.out = false;
            for w in self.work {
                (h.parts[w.at].text, h.parts[w.at].built) = (w.text, w.built);
            }
        }
    }
}

impl Job for Build {
    fn run(self: Box<Self>, _: &dyn Compiler) {
        let of = self.of;
        self.over(&|| worker::going() && SETS.lock().held.contains_key(&of));
    }
}

fn hold(parts: Vec<Part>, images: &str, by: By) -> Set {
    let held = Held { parts, images: images.into(), by, out: false, asked: false };
    let mut s = SETS.lock();
    s.serial += 1;
    let set = s.serial;
    s.held.insert(set, held);
    set
}

/// Asks for `passes`, each the file and the name in the log of one pass, of a stage that declares `images`
/// ([`pairs::images`]). The set is the caller's to [`release`]; nothing is read before the first [`poll`].
pub fn passes<'a>(passes: impl Iterator<Item = (&'a str, &'a str)>, images: &str, by: By) -> Set {
    hold(passes.map(|(resref, what)| Part::new(Of::Pass(resref.into()), what.into())).collect(), images, by)
}

/// Asks for the program of sky pair `n`, as [`passes`] does for a stage's passes.
pub fn sky(n: Names, images: &str, by: By) -> Set {
    let of = Of::Sky { vs: n.vs.into(), fs: n.fs.into(), native: n.native, cover: n.cover };
    hold([Part::new(of, format!("sky {}/{}", n.vs, n.fs))].into(), images, by)
}

/// Where `set` stands on `dev`, having taken it as far on as it goes now: a caller asks again until it is
/// [`Polled::Ready`], [`Polled::Refused`] or gone. `all` reads every text at once, for a frame that nobody sees.
pub fn poll(dev: &impl PassDevice, set: Set, all: bool) -> Polled {
    if !chain::on_game_thread() {
        return Polled::Unasked;
    }
    worker::help();
    let mut h = match SETS.lock().held.entry(set) {
        Entry::Vacant(_) => return Polled::Unasked,
        Entry::Occupied(e) if e.get().out => return Polled::Waiting,
        Entry::Occupied(e) => e.remove(),
    };
    let polled = h.step(dev, all);
    let job = (h.needs() == Needs::Compiling).then(|| h.job(set));
    SETS.lock().held.insert(set, h);
    if let Some(job) = job {
        worker::push(Box::new(job), Rank::First);
    }
    polled
}

/// Part `at` of `set`, the caller's from here on; `None` for one that is not made or was taken. A set is over once the
/// first of it is taken.
pub fn take(set: Set, at: usize) -> Option<Made> {
    SETS.lock().held.get_mut(&set)?.parts.get_mut(at)?.made.take()
}

/// Drops `set` with what was made of it and not taken. A build on its way finds that nobody waits for it.
pub fn release(dev: &impl PassDevice, set: Set) {
    let gone = SETS.lock().held.remove(&set);
    if let Some(mut h) = gone {
        h.free(dev);
    }
}

/// Drops every set: their device is about to go, and what was made with it.
pub fn clear() {
    let gone = core::mem::take(&mut SETS.lock().held);
    drop(gone);
}

#[cfg(all(test, not(miri)))]
mod tests;
