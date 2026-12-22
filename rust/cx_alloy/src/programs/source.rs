//! The live resource chain: `<resref>.shd` as the engine's resources hold it, read through one callback into the shim,
//! and the answers kept until a module or content edge. A region a content stage is translated into goes through a second
//! callback, while that translation is the shim's.
//!
//! **Thread:** the game's. The engine's resource manager is main-thread only, so once [`claim_game_thread`] has said which
//! thread that is, [`Live::open`] refuses every other one, and a [`Live`] cannot be sent. It cannot be the thread that
//! registers the callback: on Windows the extender starts on a thread of its own. Before the claim there is no worker to
//! refuse, and any thread is taken.
//!
//! **Locks.** None is held across the callback, which may come back in here: a look file's reader asks for the override.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::marker::PhantomData;

use cx_core::alloy::core::vanilla_shader::ac_edge_cache_should_clear;
use cx_core::alloy::shader::Log;
use cx_core::alloy::shader::overrides::{Cache, Lookup, Source, decode};
use cx_core::alloy::shader::splice::{Gates, Region};
use cx_core::alloy::shader::tokens::Sizes;
use cx_core::alloy::tails::spirv_is_module;
use cx_host::platform::image::current_thread_id;
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log;

/// The host's log.
pub struct HostLog;

impl Log for HostLog {
    fn info(&mut self, line: &str) {
        log::global_info(line);
    }

    fn always(&mut self, line: &str) {
        log::global_always(line);
    }
}

/// What a callback answers with; the shim holds the pointer for the callback only.
#[derive(Default)]
pub struct Reply(pub Option<Vec<u8>>);

/// Asks the shim: `kind` is one of the `KIND_*`, `name` (`len` bytes) the resref, `quiet` holds back its log lines. It
/// puts bytes in `reply`, or nothing for none, writes the content edge now current to `edge` and answers `SAYS_*` bits.
pub type ReadFn =
    unsafe extern "C" fn(kind: u32, name: *const u8, len: usize, quiet: u8, reply: *mut Reply, edge: *mut i64) -> u32;

/// One text for the shim to read, for the callback only.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Lent {
    pub ptr: *const u8,
    pub len: usize,
}

impl Lent {
    pub(super) fn of(s: &str) -> Self {
        Self::bytes(s.as_bytes())
    }

    pub(super) fn bytes(b: &[u8]) -> Self {
        Self { ptr: b.as_ptr(), len: b.len() }
    }
}

/// A [`Region`] for the shim to translate.
#[repr(C)]
pub struct RegionIn {
    pub vs: Lent,
    pub fs: Lent,
    pub what: Lent,
    pub ahead: Lent,
    /// The files already included, a line feed after each.
    pub seen: Lent,
    pub sky: u8,
    pub fragment: u8,
    pub quiet: u8,
}

/// Translates a content region: puts its body in `reply`, or nothing when the stage is refused.
pub type RegionFn = unsafe extern "C" fn(region: *const RegionIn, reply: *mut Reply);

/// No resource: only the bits.
pub const KIND_STATE: u32 = 0;
/// The bytes of `<name>.shd`.
pub const KIND_SHD: u32 = 1;
/// The silhouette look now worn, which has been tried on its own before a lit stage takes it.
pub const KIND_LOOK: u32 = 2;
/// The bytes of a stock `<name>.shd` read straight off the disk, past the engine's own memory of it.
pub const KIND_FRESH: u32 = 3;
/// The bytes of a stock `<name>.shd` as the engine itself reads them.
pub const KIND_ENGINE: u32 = 4;
/// Whose copy of `<name>.shd` wins: only [`SAYS_CONTENT`].
pub const KIND_WINNER: u32 = 5;

/// The engine's chain is up and nothing stands in for it, so an answer may be kept.
pub const SAYS_KEEP: u32 = 1;
/// A read failed that may work later: nothing is kept until the shim has asked for the reload.
pub const SAYS_RETRY: u32 = 2;
/// A content author's SPIR-V is taken (`alloy.spirv`).
pub const SAYS_MODULES: u32 = 4;
/// The engine's resource manager is there.
pub const SAYS_UP: u32 = 8;
/// The vanilla bridge is on (`alloy.vanillabridge`).
pub const SAYS_BRIDGE: u32 = 0x10;
/// Content regions are translated (`alloy.hostfs`).
pub const SAYS_HOST: u32 = 0x20;
/// The file is on the disk and could not be read: the engine's memory of it is stale and is not asked.
pub const SAYS_ON_DISK: u32 = 0x80;
/// The engine's reader was not found in this client.
pub const SAYS_NO_ENGINE: u32 = 0x100;
/// A server's or a player's copy wins.
pub const SAYS_CONTENT: u32 = 0x200;

/// The one library whose text is not read straight off the chain ([`KIND_LOOK`]).
const LOOK: &str = "cx_silhouette";

struct ChainState {
    read: Option<(ReadFn, RegionFn)>,
    /// The game's thread; 0 until claimed.
    thread: u64,
    /// A read off the game's thread has been said.
    told: bool,
    kept: Cache,
    /// The engine's texts by resref whatever its case, an absent one too, read under `engine_edge`: a content pair's
    /// variants would else read one file out of a server's archives four times over.
    engine: BTreeMap<String, Option<String>>,
    engine_edge: i64,
    /// The lit pair ahead of its splice: a dozen programs and every content pair start from it.
    lit: Option<(String, String)>,
    sizes: Sizes,
    /// Override regions keep their stub: a content copy spliced into one made a program fail to compile, so every program
    /// built for the rest of the module draws Alloy's own in its place.
    stub: bool,
}

static CHAIN: SpinMutex<ChainState> = SpinMutex::new(ChainState {
    read: None,
    thread: 0,
    told: false,
    kept: Cache::new(),
    engine: BTreeMap::new(),
    engine_edge: i64::MIN,
    lit: None,
    sizes: Sizes::new(),
    stub: false,
});

/// Registers the shim's reader and translator, for the process. False when they are registered already.
pub fn set_reader(read: ReadFn, region: RegionFn) -> bool {
    let mut s = CHAIN.lock();
    if s.read.is_some() {
        return false;
    }
    s.read = Some((read, region));
    true
}

/// The sizes a stage's tokens stand for from here on.
pub fn set_sizes(sizes: Sizes) {
    CHAIN.lock().sizes = sizes;
}

/// The sizes a stage's tokens stand for.
pub fn sizes() -> Sizes {
    CHAIN.lock().sizes
}

/// Whether override regions keep their stub.
pub fn stubbed() -> bool {
    CHAIN.lock().stub
}

/// Has override regions keep their stub, or splice again: set by a program's ladder, cleared with the module. What was set
/// before.
pub fn set_stub(on: bool) -> bool {
    core::mem::replace(&mut CHAIN.lock().stub, on)
}

/// The calling thread is the game's: the frame says so before it starts a worker that builds shader text.
pub fn claim_game_thread() {
    let id = current_thread_id();
    CHAIN.lock().thread = id;
}

/// The calling thread may reach the chain: it is the game's, or no thread has been claimed yet.
pub fn on_game_thread() -> bool {
    let here = current_thread_id();
    let thread = CHAIN.lock().thread;
    thread == 0 || thread == here
}

/// A module or content edge, or a shader reload: every kept answer is dropped.
pub fn edge() {
    let mut s = CHAIN.lock();
    s.kept.clear();
    s.engine.clear();
    s.engine_edge = i64::MIN;
    s.lit = None;
}

/// The chain, on the game's thread.
pub struct Live {
    read: (ReadFn, RegionFn),
    quiet: bool,
    _here: PhantomData<*const ()>,
}

impl Live {
    /// `None` off the game's thread, and while no reader is registered. The embedded texts then stand.
    pub fn open(quiet: bool) -> Option<Self> {
        let here = current_thread_id();
        let s = CHAIN.lock();
        if s.thread != 0 && s.thread != here {
            return None;
        }
        Some(Self { read: s.read?, quiet, _here: PhantomData })
    }

    fn ask(&self, kind: u32, name: &str) -> Answer {
        let (mut reply, mut edge) = (Reply::default(), 0);
        // SAFETY: the shim registered `read` for the process; `name`, `reply` and `edge` outlive the call, and no lock is held
        let says = unsafe {
            (self.read.0)(kind, name.as_ptr(), name.len(), u8::from(self.quiet), &raw mut reply, &raw mut edge)
        };
        Answer { bytes: reply.0, says, edge }
    }

    fn says(&self, bit: u32) -> bool {
        self.ask(KIND_STATE, "").says & bit != 0
    }
}

struct Answer {
    bytes: Option<Vec<u8>>,
    says: u32,
    edge: i64,
}

/// A stock file's text: a byte order mark ahead of `#version` is a compile error.
fn stock(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}').into()
}

impl Source for Live {
    fn shd(&mut self, resref: &str) -> Lookup {
        let keep = self.says(SAYS_KEEP);
        if keep {
            let kept = CHAIN.lock().kept.get(resref);
            if let Some(kept) = kept {
                return kept;
            }
        }
        let Answer { bytes, says, .. } = self.ask(KIND_SHD, resref);
        let retry = says & SAYS_RETRY != 0;
        let answer = match bytes {
            Some(b) => decode(resref, &b, says & SAYS_MODULES != 0, self.quiet, &mut HostLog),
            None if retry => Lookup::TryAgain,
            None => Lookup::Absent,
        };
        if keep && !retry {
            CHAIN.lock().kept.put(resref, answer.clone());
        }
        answer
    }

    fn library(&mut self, resref: &str) -> Option<String> {
        if resref != LOOK {
            return self.shd(resref).text();
        }
        String::from_utf8(self.ask(KIND_LOOK, resref).bytes?).ok()
    }

    fn module(&mut self, resref: &str) -> Option<Vec<u8>> {
        // not kept with the texts: it is asked for once a build, and only where one is taken
        if !self.says(SAYS_MODULES) {
            return None;
        }
        self.ask(KIND_SHD, resref).bytes.filter(|b| spirv_is_module(b))
    }

    fn hush(&mut self, quiet: bool) -> bool {
        core::mem::replace(&mut self.quiet, quiet)
    }

    fn up(&mut self) -> bool {
        self.says(SAYS_UP)
    }

    fn engine(&mut self, resref: &str) -> Option<String> {
        let fresh = self.ask(KIND_FRESH, resref);
        if let Some(b) = fresh.bytes {
            return Some(stock(&b));
        }
        if fresh.says & SAYS_ON_DISK != 0 {
            return None;
        }
        if fresh.says & SAYS_NO_ENGINE != 0 {
            if !self.quiet {
                log::global_info("VanillaShader: AurResGet/AurResGetData/AurResFree unresolved -- no text to splice");
            }
            return None;
        }
        let name = resref.to_ascii_lowercase();
        {
            let mut s = CHAIN.lock();
            if ac_edge_cache_should_clear(s.engine_edge, fresh.edge) {
                s.engine.clear();
                s.engine_edge = fresh.edge;
            }
            if let Some(held) = s.engine.get(&name) {
                return held.clone();
            }
        }
        let text = self.ask(KIND_ENGINE, resref).bytes.map(|b| stock(&b));
        let mut s = CHAIN.lock();
        // an edge that came in from inside the read has dropped what this one belongs to
        if s.engine_edge == fresh.edge {
            s.engine.insert(name, text.clone());
        }
        text
    }

    fn from_content(&mut self, resref: &str) -> bool {
        self.ask(KIND_WINNER, resref).says & SAYS_CONTENT != 0
    }

    fn gates(&mut self) -> Gates {
        let says = self.ask(KIND_STATE, "").says;
        Gates { bridge: says & SAYS_BRIDGE != 0, host: says & SAYS_HOST != 0, stub: stubbed() }
    }

    fn lit_pair(&mut self) -> Option<(String, String)> {
        if self.says(SAYS_KEEP) { CHAIN.lock().lit.clone() } else { None }
    }

    fn keep_lit_pair(&mut self, vs: &str, fs: &str) {
        if self.says(SAYS_KEEP) {
            CHAIN.lock().lit = Some((vs.into(), fs.into()));
        }
    }

    fn region(&mut self, r: &Region) -> Option<String> {
        let mut seen = String::new();
        for s in r.seen {
            seen.push_str(s);
            seen.push('\n');
        }
        let args = RegionIn {
            vs: Lent::of(r.vs),
            fs: Lent::of(r.fs),
            what: Lent::of(r.what),
            ahead: Lent::of(r.ahead),
            seen: Lent::of(&seen),
            sky: u8::from(r.sky),
            fragment: u8::from(r.fragment),
            quiet: u8::from(self.quiet),
        };
        let mut reply = Reply::default();
        // SAFETY: as in `ask`; every text `args` lends outlives the call
        unsafe { (self.read.1)(&raw const args, &raw mut reply) };
        String::from_utf8(reply.0?).ok()
    }
}

/// The chain with nothing in it.
struct Empty;

impl Source for Empty {
    fn shd(&mut self, _: &str) -> Lookup {
        Lookup::Absent
    }
}

/// Runs `f` over the live chain, or over an empty one where [`Live::open`] refuses: what a warm-up's thread builds from.
pub fn with_chain_if_here<T>(quiet: bool, f: impl FnOnce(&mut dyn Source) -> T) -> T {
    match Live::open(quiet) {
        Some(mut live) => f(&mut live),
        None => f(&mut Empty),
    }
}

/// [`with_chain_if_here`] for a caller that wants the overrides: one off the game's thread is said, once.
pub fn with_chain<T>(quiet: bool, f: impl FnOnce(&mut dyn Source) -> T) -> T {
    let here = current_thread_id();
    let first = {
        let mut s = CHAIN.lock();
        s.thread != 0 && s.thread != here && !core::mem::replace(&mut s.told, true)
    };
    if first {
        log::global_always("shader override: asked for off the game's thread -- the embedded text stands there");
    }
    with_chain_if_here(quiet, f)
}

#[cfg(test)]
mod tests;
