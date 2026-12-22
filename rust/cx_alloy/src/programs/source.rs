//! The live resource chain: `<resref>.shd` as the engine's resources hold it, read through one callback into the shim,
//! and the answers kept until a module or content edge.
//!
//! **Thread:** the game's. The engine's resource manager is main-thread only, so once [`claim_game_thread`] has said which
//! thread that is, [`Live::open`] refuses every other one, and a [`Live`] cannot be sent. It cannot be the thread that
//! registers the callback: on Windows the extender starts on a thread of its own. Before the claim there is no worker to
//! refuse, and any thread is taken.
//!
//! **Locks.** None is held across the callback, which may come back in here: a look file's reader asks for the override.

use alloc::string::String;
use alloc::vec::Vec;
use core::marker::PhantomData;

use cx_core::alloy::shader::Log;
use cx_core::alloy::shader::overrides::{Cache, Lookup, Source, decode};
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
/// puts bytes in `reply`, or nothing for none, and answers `SAYS_*` bits.
pub type ReadFn = unsafe extern "C" fn(kind: u32, name: *const u8, len: usize, quiet: u8, reply: *mut Reply) -> u32;

/// No resource: only the bits.
pub const KIND_STATE: u32 = 0;
/// The bytes of `<name>.shd`.
pub const KIND_SHD: u32 = 1;
/// The silhouette look now worn, which has been tried on its own before a lit stage takes it.
pub const KIND_LOOK: u32 = 2;

/// The engine's chain is up and nothing stands in for it, so an answer may be kept.
pub const SAYS_KEEP: u32 = 1;
/// A read failed that may work later: nothing is kept until the shim has asked for the reload.
pub const SAYS_RETRY: u32 = 2;
/// A content author's SPIR-V is taken (`alloy.spirv`).
pub const SAYS_MODULES: u32 = 4;

/// The one library whose text is not read straight off the chain ([`KIND_LOOK`]).
const LOOK: &str = "cx_silhouette";

struct ChainState {
    read: Option<ReadFn>,
    /// The game's thread; 0 until claimed.
    thread: u64,
    /// A read off the game's thread has been said.
    told: bool,
    kept: Cache,
}

static CHAIN: SpinMutex<ChainState> = SpinMutex::new(ChainState { read: None, thread: 0, told: false, kept: Cache::new() });

/// Registers the shim's reader, for the process. False when one is registered already.
pub fn set_reader(read: ReadFn) -> bool {
    let mut s = CHAIN.lock();
    if s.read.is_some() {
        return false;
    }
    s.read = Some(read);
    true
}

/// The calling thread is the game's: the frame says so before it starts a worker that builds shader text.
pub fn claim_game_thread() {
    let id = current_thread_id();
    CHAIN.lock().thread = id;
}

/// A module or content edge, or a shader reload: every kept answer is dropped.
pub fn edge() {
    CHAIN.lock().kept.clear();
}

/// The chain, on the game's thread.
pub struct Live {
    read: ReadFn,
    quiet: bool,
    _here: PhantomData<*const ()>,
}

impl Live {
    /// `None`, said once, off the game's thread; `None` while no reader is registered. The embedded texts then stand.
    pub fn open(quiet: bool) -> Option<Self> {
        let here = current_thread_id();
        let mut s = CHAIN.lock();
        if s.thread != 0 && s.thread != here {
            let first = !core::mem::replace(&mut s.told, true);
            drop(s);
            if first {
                log::global_always("shader override: asked for off the game's thread -- the embedded text stands there");
            }
            return None;
        }
        Some(Self { read: s.read?, quiet, _here: PhantomData })
    }

    fn ask(&self, kind: u32, name: &str) -> (Option<Vec<u8>>, u32) {
        let mut reply = Reply::default();
        // SAFETY: the shim registered `read` for the process; `name` and `reply` outlive the call, and no lock is held
        let says = unsafe { (self.read)(kind, name.as_ptr(), name.len(), u8::from(self.quiet), &raw mut reply) };
        (reply.0, says)
    }
}

impl Source for Live {
    fn shd(&mut self, resref: &str) -> Lookup {
        let keep = self.ask(KIND_STATE, resref).1 & SAYS_KEEP != 0;
        if keep {
            let kept = CHAIN.lock().kept.get(resref);
            if let Some(kept) = kept {
                return kept;
            }
        }
        let (bytes, says) = self.ask(KIND_SHD, resref);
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
        String::from_utf8(self.ask(KIND_LOOK, resref).0?).ok()
    }
}

/// The chain with nothing in it.
struct Empty;

impl Source for Empty {
    fn shd(&mut self, _: &str) -> Lookup {
        Lookup::Absent
    }
}

/// Runs `f` over the live chain, or over an empty one where [`Live::open`] refuses.
pub fn with_chain<T>(quiet: bool, f: impl FnOnce(&mut dyn Source) -> T) -> T {
    match Live::open(quiet) {
        Some(mut live) => f(&mut live),
        None => f(&mut Empty),
    }
}

#[cfg(test)]
mod tests;
