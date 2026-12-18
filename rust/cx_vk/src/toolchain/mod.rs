//! The native toolchain the backend is built on, loaded once per process: the machine's Vulkan loader, the staged
//! shaderc (GLSL to SPIR-V) and the staged VMA (memory allocator). The FidelityFX leaf (`cxfsr`) is not loaded
//! here: it is linked statically, and `execute/upscale.rs` and `execute/dof.rs` call it directly.
//!
//! [`ToolchainState`] is the one lifetime owner: a process-wide `LazyGlobal` set by [`Toolchain::init`] from
//! the install folder the shim names. Every staged library is opened by absolute path inside that folder (the
//! loader by name, then by the known distribution paths), and never closed: function pointers taken from it
//! are `'static`.
//!
//! Thread contract: [`Toolchain::init`] runs once, first, on the game thread; every other function here may be
//! called from any thread (shaderc compiles and the SPIR-V cache are internally synchronized).

pub mod dylib;
pub mod loader;
pub mod shaderc;
pub mod vma;

use alloc::string::String;
use core::sync::atomic::AtomicU32;
use cx_host::platform::sync::{LazyGlobal, SpinMutex};

/// Everything the toolchain loaded. Fields are `None` when that library was refused; [`Toolchain::refusal`]
/// names why.
pub struct ToolchainState {
    /// The Vulkan loader's entry.
    pub(crate) vulkan: Option<loader::Vulkan>,
    /// shaderc's C API.
    pub(crate) shaderc: Option<shaderc::Shaderc>,
    /// VMA's C API.
    pub(crate) vma: Option<vma::VmaFns>,
    /// Compiled SPIR-V by cache key, with the on-disk cache's folder and damage tally.
    pub(crate) spirv: SpinMutex<shaderc::SpirvCache>,
    /// Stages shaderc compiled since start (not answered from a cache): `cxrs_vk_tc_fresh_compiles`.
    pub(crate) fresh: AtomicU32,
    /// Compiles that ran shaderc with a notice owed after the fact, drained by `cxrs_vk_tc_take_notices`.
    pub(crate) notices: AtomicU32,
    /// Why each library that was refused was refused, "; " between them, for `cxrs_vk_tc_refusal`.
    pub(crate) refusal: SpinMutex<String>,
}

/// The name the rest of the crate reaches the toolchain by.
pub type Toolchain = ToolchainState;

static TOOLCHAIN: LazyGlobal<ToolchainState> = LazyGlobal::new();

impl Toolchain {
    /// Loads the toolchain from `folder` (first call wins; later calls return the same toolchain whatever
    /// folder they name). Never fails: a library that does not load leaves its field `None`.
    /// Precondition: game thread, before any device is opened.
    pub fn init(folder: &str) -> &'static Toolchain {
        TOOLCHAIN.get_or_init(|| Toolchain::load(folder))
    }

    /// The loaded toolchain, or `None` before [`Toolchain::init`]. Any thread.
    pub fn get() -> Option<&'static Toolchain> {
        TOOLCHAIN.get()
    }

    /// Opens every library under `folder` and resolves its functions; what could not load is named in `refusal`.
    fn load(folder: &str) -> Toolchain {
        use core::fmt::Write;
        let mut why = crate::error::LineBuf::new();
        let vulkan = match loader::open() {
            Ok(v) => Some(v),
            Err(e) => {
                let _ = write!(why, "Vulkan loader could not be initialized: {e:?}");
                None
            }
        };
        let (mut why_shaderc, mut why_vma) = (crate::error::LineBuf::new(), crate::error::LineBuf::new());
        let shaderc = shaderc::Shaderc::load(folder, &mut why_shaderc);
        let vma = vma::VmaFns::load(folder, &mut why_vma);
        Toolchain {
            vulkan,
            shaderc,
            vma,
            spirv: SpinMutex::new(shaderc::SpirvCache::new()),
            fresh: AtomicU32::new(0),
            notices: AtomicU32::new(0),
            refusal: SpinMutex::new(join_refusals(&[why.as_str(), why_shaderc.as_str(), why_vma.as_str()])),
        }
    }

    /// Writes why each refused library was refused into `out` (see [`crate::error::TextOut`]).
    pub fn refusal(&self, out: &mut crate::error::TextOut<'_>) {
        use core::fmt::Write;
        let _ = out.write_str(&self.refusal.lock());
    }
}

/// The refusals that say something, "; " between them: each library's reason reads as its own clause.
fn join_refusals(parts: &[&str]) -> String {
    let mut out = String::new();
    for part in parts.iter().filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push_str("; ");
        }
        out.push_str(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_are_told_apart() {
        assert_eq!(join_refusals(&["", "", ""]), "");
        assert_eq!(join_refusals(&["", "shaderc is missing", ""]), "shaderc is missing");
        assert_eq!(join_refusals(&["no loader", "", "VMA lacks vmaCreateAllocator"]), "no loader; VMA lacks vmaCreateAllocator");
    }
}
