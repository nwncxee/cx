//! Which text a stage is built from once the resource chain has had its say: a `<resref>.shd` override of the stage,
//! the library overrides inside whichever text won, and the embedded default back again where an override would read a
//! uniform block's terms as loose uniforms. No compiler, no device and no engine: the chain answers through [`Source`].

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::Log;
use super::source::{content, expand, get};
use super::splice::Gates;
use crate::alloy::core::renderer_contract::{ac_block_safe, ac_pass_safe};
use crate::alloy::core::types::BuildVersion;
use crate::alloy::tails::{SHADER_MAX_EXPANDED_CHARS, spirv_is_module};

/// The largest override file read as text, in bytes.
pub const MAX_BYTES: usize = SHADER_MAX_EXPANDED_CHARS as usize;

/// What the resource chain holds for a resref.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// Nothing supplies it: the common case.
    Absent,
    /// A SPIR-V module, which is not text.
    Module,
    /// A text past the size limit or the include budget.
    Refused,
    /// It is there and could not be read this time.
    TryAgain,
    /// Its text, its includes spliced as an embedded stage's are.
    Text(String),
}

impl Lookup {
    /// The text; `None` for every other answer, which the embedded text then stands in for.
    pub fn text(self) -> Option<String> {
        match self {
            Self::Text(t) => Some(t),
            _ => None,
        }
    }
}

/// The resource chain. A live one reads the engine and so belongs to the game thread: hold it as `&mut dyn Source`,
/// which is not `Send`.
pub trait Source {
    /// `<resref>.shd`.
    fn shd(&mut self, resref: &str) -> Lookup;

    /// The text to swap in for the embedded library `resref`.
    fn library(&mut self, resref: &str) -> Option<String> {
        self.shd(resref).text()
    }

    /// The bytes of `<resref>.shd` where [`Self::shd`] answered [`Lookup::Module`]; `None` while modules are not taken.
    fn module(&mut self, _resref: &str) -> Option<Vec<u8>> {
        None
    }

    /// Holds back the chain's own log lines, or lets them out again. What was set before.
    fn hush(&mut self, _quiet: bool) -> bool {
        false
    }

    /// The engine's resource manager is there to answer at all.
    fn up(&mut self) -> bool {
        false
    }

    /// The engine's own text for a stock `<resref>.shd`, as it is written.
    fn engine(&mut self, _resref: &str) -> Option<String> {
        None
    }

    /// The winning copy of `<resref>.shd` is a server's or a player's, not the game's own.
    fn from_content(&mut self, _resref: &str) -> bool {
        false
    }

    /// What the splice may ask for.
    fn gates(&mut self) -> Gates {
        Gates { bridge: true, host: true, stub: false }
    }

    /// The lit pair kept from an earlier program of this module, ahead of its splice.
    fn lit_pair(&mut self) -> Option<(String, String)> {
        None
    }

    /// Keeps the lit pair for the module, where an answer may be kept at all.
    fn keep_lit_pair(&mut self, _vs: &str, _fs: &str) {}

    /// The client's build, which a hosted stage is told; zeros where nothing knows it.
    fn build(&mut self) -> BuildVersion {
        BuildVersion { version: 0, revision: 0 }
    }
}

/// What the bytes of `<resref>.shd` are. `quiet` holds back this file's own lines; a text past the include budget is
/// said either way. `modules_taken`: a content author's SPIR-V is accepted (`alloy.spirv`), which the line tells.
pub fn decode(resref: &str, bytes: &[u8], modules_taken: bool, quiet: bool, log: &mut dyn Log) -> Lookup {
    if spirv_is_module(bytes) {
        if !quiet {
            let then = if modules_taken {
                "the stage's own text still answers for its interface"
            } else {
                "IGNORED, set alloy.spirv=1 in cx.cfg to accept it"
            };
            log.info(&format!("shader override: {resref}.shd is a SPIR-V module, not text -- {then}"));
        }
        return Lookup::Module;
    }
    if bytes.len() > MAX_BYTES {
        if !quiet {
            let n = bytes.len();
            log.always(&format!("shader override: refused {resref}.shd ({n} bytes > {MAX_BYTES} byte ceiling)"));
        }
        return Lookup::Refused;
    }
    // a BOM ahead of #version is a compile error, and an editor on Windows writes one without asking
    let text = String::from_utf8_lossy(bytes);
    if !quiet {
        log.info(&format!("shader override: {resref}.shd from resman ({} bytes)", bytes.len()));
    }
    // its includes spliced as an embedded stage's are: unspliced, a block it includes reads as members named with no
    // block declaring them, and the stage contracts refuse it
    expand(text.trim_start_matches('\u{feff}'), resref, log).map_or(Lookup::Refused, Lookup::Text)
}

/// The uniform blocks an override is held to, and the library that declares each.
const BLOCKS: [(&str, &str); 5] = [
    ("CxCull", "cx_cullblk.glsl"),
    ("CxDeferred", "cx_defblk.glsl"),
    ("CxSsao", "cx_ssaolib.glsl"),
    ("CxEngine", "cx_envblk.glsl"),
    ("CxImpulses", "cx_impulses.glsl"),
];

/// Does a stage that reads the pass terms read them from the `CxPass` block the frame fills? An override still declaring
/// `uniform vec4 uLocalLight[64];` links cleanly and reads zeros -- a world with no local shadows and nothing in the log --
/// and one declaring a stale block reads every later member at the wrong offset.
pub fn pass_safe(src: &str, log: &mut dyn Log) -> bool {
    ac_pass_safe(src, &get("cx_pass.glsl", log))
}

/// Every Alloy uniform block `src` reads is the one the extender fills: it declares the library's body, or names no
/// member of it. `embedded` is the shipped text `src` stands in for, and it says which blocks the stage reads: `uProj`
/// and `uRect` are loose uniforms of other stages, which this must not refuse.
pub fn blocks_safe(embedded: &str, src: &str, log: &mut dyn Log) -> bool {
    pass_safe(src, log) && BLOCKS.iter().all(|(block, lib)| ac_block_safe(embedded, src, block, &get(lib, log)))
}

/// The G-buffer's last target as it was declared before the pixel's own layer joined the water in it. A float written to
/// an integer target, or sampled from one, has no defined value, and the program builds all the same.
const OLD_LANES: [&str; 2] = ["out float oGb3", " sampler2D uWxStand"];

/// Why `src` may not stand in for `embedded`: a uniform block of its own ([`blocks_safe`]), or a G-buffer target of an
/// older type. `None` when it may.
pub fn stale(embedded: &str, src: &str, log: &mut dyn Log) -> Option<&'static str> {
    if !blocks_safe(embedded, src, log) {
        return Some("reads a uniform block's terms outside the block");
    }
    OLD_LANES.iter().any(|l| src.contains(l)).then_some("declares the G-buffer's water as a float")
}

/// One stage of an overridable pair: its resref and its embedded text.
#[derive(Clone, Copy)]
pub struct Stage<'a> {
    pub resref: &'a str,
    pub embedded: &'a str,
}

/// What a pair is built from.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Pair {
    /// The vertex text; `None` for the embedded one, which no override reached.
    pub vs: Option<String>,
    /// The fragment text, as `vs`.
    pub fs: Option<String>,
    /// A stage override won either stage. A library swap alone leaves it false.
    pub staged: bool,
}

/// `src` with the chain's libraries swapped in; `None` when it stands as it is.
pub fn swap(src: &str, chain: &mut dyn Source, log: &mut dyn Log) -> Option<String> {
    content(src, &mut |r| chain.library(r), log)
}

/// An overridable pair's texts, unchecked: the stage overrides first, then the libraries inside whichever text won, a
/// stage override's own among them.
pub fn read_pair(vs: Stage, fs: Stage, chain: &mut dyn Source, log: &mut dyn Log) -> Pair {
    let (ovs, ofs) = (chain.shd(vs.resref).text(), chain.shd(fs.resref).text());
    let staged = ovs.is_some() || ofs.is_some();
    let mut built = |over: Option<String>, embedded: &str| swap(over.as_deref().unwrap_or(embedded), chain, log).or(over);
    Pair { vs: built(ovs, vs.embedded), fs: built(ofs, fs.embedded), staged }
}

/// [`read_pair`], back to the embedded pair, said unless `quiet`, when either text is [`stale`].
pub fn pair(vs: Stage, fs: Stage, chain: &mut dyn Source, what: &str, quiet: bool, log: &mut dyn Log) -> Pair {
    let p = read_pair(vs, fs, chain, log);
    let mut why = |s: Stage, t: &Option<String>| stale(s.embedded, t.as_deref().unwrap_or(s.embedded), log);
    let Some(why) = why(vs, &p.vs).or_else(|| why(fs, &p.fs)) else { return p };
    if !quiet {
        log.info(&format!("{what}: an override .shd {why} -- building the embedded default"));
    }
    Pair::default()
}

/// [`swap`], refused, said unless `quiet`, when it leaves the stage [`stale`]. `None`
/// when `src` stands: a lit pair has already had its swaps, and a second one gives the same text again.
pub fn lib(src: &str, chain: &mut dyn Source, what: &str, quiet: bool, log: &mut dyn Log) -> Option<String> {
    let swapped = swap(src, chain, log).filter(|t| t != src)?;
    let Some(why) = stale(src, &swapped, log) else { return Some(swapped) };
    if !quiet {
        log.info(&format!("{what}: a library override .shd {why} -- using the embedded libraries"));
    }
    None
}

/// The answers kept for one module, by resref whatever its case.
#[derive(Default)]
pub struct Cache(BTreeMap<String, Lookup>);

impl Cache {
    pub const fn new() -> Self {
        Self(BTreeMap::new())
    }

    pub fn get(&self, resref: &str) -> Option<Lookup> {
        self.0.get(&resref.to_ascii_lowercase()).cloned()
    }

    pub fn put(&mut self, resref: &str, answer: Lookup) {
        self.0.insert(resref.to_ascii_lowercase(), answer);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}
