//! Building a pass a native stage declares ([`cx_core::alloy::shader::stage_pass`]) as a pipeline the shim owns: in the
//! wrapper's override first, then in the shipped one. At once ([`load`]), or with the rest of its stage off the game's thread
//! ([`super::stage_set`]).
//!
//! **Thread:** the game's, but for [`text`] and [`module`]. **Locks:** as [`super::slots`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use cx_core::alloy::shader::Log;
use cx_core::alloy::shader::authored::{bindings, shifted, unnamed};
use cx_core::alloy::shader::program::DeviceOpts;
use cx_core::alloy::shader::slots::StageImage;
use cx_core::alloy::shader::stage_pass::{self, WRAPPER, local_size, translate, unfed};
use cx_core::graphics::vk::glsl::GlslProgramOut;
use cx_vk::types::{PipelineId, ShaderKind};

use super::build::Compiler;
use super::dispatch::{Layout, Offer, own};
use super::slots;
use super::source::{self as chain, HostLog, with_chain, with_chain_if_here};
use crate::PASS_OWNED;
use crate::device::PassDevice;

/// One pass: its file, what the log and the device call it, and the images its stage declares.
#[derive(Clone, Copy, Debug)]
pub struct Pass<'a> {
    pub resref: &'a str,
    pub what: &'a str,
    pub images: &'a [StageImage<'a>],
}

/// A pass the caller now owns, with what it fills and binds of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// Null for one whose module has no pipeline yet.
    pub pipe: PipelineId,
    pub declares: GlslProgramOut,
    pub layout: Layout,
    /// The workgroup's side along each axis.
    pub group: [i32; 3],
}

/// The slot of [`PASS_OWNED`] the seam is told a stage's pass by; no dispatch is there.
const SLOT: u32 = 0x100;

/// A pass's text built: its module and what it declares; `Err` is what the log says after its name. Any thread: it takes no
/// resource chain.
fn build(
    what: &str,
    images: &[StageImage],
    text: &str,
    device: DeviceOpts,
    with: &dyn Compiler,
) -> Result<(Vec<u8>, Made), String> {
    let mut t = translate(text, images, device).map_err(|why| format!(" -- {why}"))?;
    if let Some(e) = &t.error {
        return Err(format!(" did not translate -- {e}"));
    }
    if let Some(name) = unfed(&t) {
        return Err(format!(" declares block {name}, which a pass has no buffer for on Vulkan"));
    }
    let compiled = with.compile(&t.cs.replace("gl_VertexID", "gl_VertexIndex"), what, ShaderKind::Compute);
    let spirv = compiled.map_err(|e| format!(" did not compile -- {e}"))?;
    // a binding the module reads and no declaration names is one the dispatch leaves unbound: a hang, not a wrong picture
    if let Some(b) = unnamed(&spirv, &t.opaques) {
        return Err(format!(" reads set 0 binding {b}, which its translation names no resource for -- not run"));
    }
    let used = bindings(&spirv);
    t.opaques.retain(|o| o.set != 0 || used.contains(&shifted(o)));
    let (layout, group) = (Layout::of(&t.loose, &spirv), local_size(&t.cs));
    Ok((spirv, Made { pipe: PipelineId::NULL, declares: t, layout, group }))
}

/// Says that the shipped wrapper takes the place of its override in pass `what`.
pub(super) fn say_lost(what: &str, log: &mut dyn Log) {
    log.info(&format!("{what}: the {WRAPPER} override did not build -- taking the embedded wrapper"));
}

/// The module of pass `what`'s `text`, which is in the wrapper's override (`over`) or the shipped one; `None`, said, when it
/// does not build. Any thread.
pub(super) fn module(
    what: &str,
    images: &[StageImage],
    over: bool,
    text: &str,
    device: DeviceOpts,
    with: &dyn Compiler,
    log: &mut dyn Log,
) -> Option<(Vec<u8>, Made)> {
    build(what, images, text, device, with)
        .map_err(|why| {
            log.always(&format!("StageResources: {what}{why}"));
            if over {
                say_lost(what, log);
            }
        })
        .ok()
}

/// Builds `p` from `next`'s texts, the wrapper's override (`true`) and then the shipped one, until one is made. `None`,
/// said, when none was.
pub fn climb(
    p: &Pass,
    next: &mut dyn FnMut(bool, &mut dyn Log) -> Option<String>,
    device: DeviceOpts,
    with: &dyn Compiler,
    make: &mut dyn FnMut(&Offer) -> Option<PipelineId>,
    log: &mut dyn Log,
) -> Option<Made> {
    for over in [true, false] {
        let Some(text) = next(over, log) else { continue };
        let Some((spirv, made)) = module(p.what, p.images, over, &text, device, with, log) else { continue };
        let offer = Offer { label: p.what, a: &spirv, b: &[], declares: &made.declares, layout: &made.layout, last: true };
        if let Some(pipe) = make(&offer) {
            return Some(Made { pipe, ..made });
        }
        // the device has said why
        if over {
            say_lost(p.what, log);
        }
    }
    None
}

/// Pass `resref`'s text in the wrapper's override (`over`), `None` without one, or in the shipped wrapper. Game thread.
pub(super) fn read(resref: &str, what: &str, over: bool, log: &mut dyn Log) -> Option<String> {
    let sizes = chain::sizes();
    with_chain(false, |c| stage_pass::resolve(resref, what, over, &sizes, c, log))
}

/// Builds `p` on `dev`; `None`, said, when it was refused.
pub fn load(dev: Option<&impl PassDevice>, p: &Pass, device: DeviceOpts, with: &dyn Compiler) -> Option<Made> {
    if !slots::may_load(dev) {
        return None;
    }
    let mut next = |over, log: &mut dyn Log| read(p.resref, p.what, over, log);
    let mut make = |o: &Offer| {
        let mut pipe = PipelineId::NULL;
        (own(dev, PASS_OWNED, SLOT, o, &mut pipe) == 0).then_some(pipe)
    };
    climb(p, &mut next, device, with, &mut make, &mut HostLog)
}

/// `p`'s text in the shipped wrapper as Vulkan GLSL; an error in its place says why there is none. Any thread: off the
/// game's the chain is empty.
pub fn text(p: &Pass, device: DeviceOpts) -> GlslProgramOut {
    let sizes = chain::sizes();
    let src = with_chain_if_here(false, |c| stage_pass::resolve(p.resref, p.what, false, &sizes, c, &mut HostLog));
    let made = translate(src.as_deref().unwrap_or(""), p.images, device);
    made.unwrap_or_else(|why| GlslProgramOut { error: Some(why), ..GlslProgramOut::default() })
}

#[cfg(test)]
pub(super) mod tests;
