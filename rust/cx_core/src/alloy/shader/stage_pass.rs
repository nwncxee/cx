//! A pass a native stage declares (`#pragma cx_pass`): its text is the wrapper [`WRAPPER`] with the pass's own file in the
//! wrapper's region, over the binding table with the stage's images in it. [`resolve`] asks the resource chain and is the
//! game thread's; the rest is given plain text.

use alloc::format;
use alloc::string::String;

use super::Log;
use super::overrides::{self, Source};
use super::program::DeviceOpts;
use super::slots::{StageImage, stage_units};
use super::source::get;
use super::splice::{self, Ask};
use super::tokens::{self, Sizes};
use super::units::Units;
use crate::graphics::vk::glsl::types::{BIND_STORAGE_BLOCK, BIND_UNIFORM_BLOCK, GLSL_LOOSE_BINDING};
use crate::graphics::vk::glsl::{GlslProgramOut, glsl_mask_comments, glsl_resolve_int, glsl_translate_compute};

/// The wrapper every pass is built in, an overridable stage.
pub const WRAPPER: &str = "cx_pass_cs";
/// Where the wrapper names the file its region takes.
const TOKEN: &str = "$PASSCS$";
/// The storage images a pass may bind (the shim's `StageResources.PassImgUnits`).
const IMAGE_UNITS: u32 = 8;
/// The uniform blocks a pass is given besides its own: the engine's and the sky's (the shim's `UboSlots`).
const UBO_ENGINE: u32 = 2;
const UBO_SKY: u32 = 7;

/// Pass `resref`'s text in the wrapper's override (`over`), `None` without one, or in the shipped wrapper. Game thread.
pub fn resolve(
    resref: &str,
    what: &str,
    over: bool,
    sizes: &Sizes,
    chain: &mut dyn Source,
    log: &mut dyn Log,
) -> Option<String> {
    let wrapper = if over { chain.shd(WRAPPER).text()? } else { get(&format!("{WRAPPER}.glsl"), log) };
    let src = wrapper.replace(TOKEN, resref);
    let src = overrides::lib(&src, chain, what, false, log).unwrap_or(src);
    let ask = Ask { what, quiet: false, from_content: true, host: true };
    Some(tokens::expand(splice::splice(&src, ask, chain, log).as_ref().map_or(&src, |s| &s.text), sizes))
}

/// `text` as Vulkan GLSL with `images` on units of their own; `Err` when they do not fit.
pub fn translate(text: &str, images: &[StageImage], device: DeviceOpts) -> Result<GlslProgramOut, String> {
    let units = stage_units(Units::World.table(), text, images, IMAGE_UNITS)?;
    Ok(glsl_translate_compute(text, &units, &[], 0, device.scalar_blocks))
}

/// The first block `t` declares that a pass is given no buffer for.
pub fn unfed(t: &GlslProgramOut) -> Option<&str> {
    let fed = [UBO_ENGINE, UBO_SKY, GLSL_LOOSE_BINDING];
    let unfed = |kind, binding| kind == BIND_STORAGE_BLOCK || kind == BIND_UNIFORM_BLOCK && !fed.contains(&binding);
    t.opaques.iter().find(|o| o.set == 0 && unfed(o.kind, o.binding)).map(|o| o.name.as_str())
}

/// The workgroup `cs` declares, 1 along an axis it does not; the last declaration of an axis counts.
pub fn local_size(cs: &str) -> [i32; 3] {
    const NAME: &str = "local_size_";
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mask = glsl_mask_comments(cs.as_bytes());
    let mask = core::str::from_utf8(&mask).unwrap_or("");
    let mut group = [1; 3];
    for (at, _) in mask.match_indices(NAME) {
        if at > 0 && word(mask.as_bytes()[at - 1]) {
            continue;
        }
        let rest = &mask[at + NAME.len()..];
        let Some(axis) = rest.bytes().next().and_then(|b| b"xyz".iter().position(|&a| a == b)) else { continue };
        let Some(value) = rest[1..].trim_start().strip_prefix('=').map(str::trim_start) else { continue };
        let value = &value[..value.bytes().position(|b| !word(b)).unwrap_or(value.len())];
        if !value.is_empty() {
            group[axis] = glsl_resolve_int(value, cs).unwrap_or(1).max(1);
        }
    }
    group
}
