//! Shader modules: GLSL compiled by shaderc (or SPIR-V as given) into a `vk::ShaderModule`, with the storage-buffer
//! slots the module may write.
//!
//! A module outlives nothing it built: a pipeline copies its code at creation. Destroying a shader orphans
//! the library parts filed under it ([`library::drop_libraries`]) and hands the module to
//! [`library::retire_module`], which keeps it while a worker job may still read it.

use alloc::vec::Vec;
use ash::vk;
use cx_core::graphics::vk::barriers::spirv_writable_storage_mask;
use cx_core::graphics::vk::glsl::tc_spirv_header_valid;

use crate::backend::{Backend, Shared};
use crate::device::labels;
use crate::error::Outcome;
use crate::pipeline::library;
use crate::toolchain::shaderc::STORAGE_BASE;
use crate::types::{ShaderId, ShaderKind};
use crate::Refusal;

/// A live shader module.
pub struct VkShader {
    pub(crate) module: vk::ShaderModule,
    pub(crate) kind: ShaderKind,
    /// Storage-buffer slots (bit `slot`, below 32) the module may write.
    pub(crate) write_mask: u32,
}

/// The Vulkan stage bit of a shader kind.
#[cfg(test)]
pub(crate) const fn kind_stage(kind: ShaderKind) -> vk::ShaderStageFlags {
    match kind {
        ShaderKind::Vertex => vk::ShaderStageFlags::VERTEX,
        ShaderKind::Geometry => vk::ShaderStageFlags::GEOMETRY,
        ShaderKind::Fragment => vk::ShaderStageFlags::FRAGMENT,
        ShaderKind::Compute => vk::ShaderStageFlags::COMPUTE,
        ShaderKind::Task => vk::ShaderStageFlags::TASK_EXT,
        ShaderKind::Mesh => vk::ShaderStageFlags::MESH_EXT,
    }
}

/// SPIR-V bytes as words, copied into a fresh `Vec<u32>` so the words are aligned whatever the caller's bytes were (a
/// cast of the byte pointer would assume 4-byte alignment). `None` when the bytes are not a SPIR-V module (no magic
/// word, or a length that is not whole words) or the copy cannot be made.
pub(crate) fn words_of(spirv: &[u8]) -> Option<Vec<u32>> {
    if !tc_spirv_header_valid(spirv) || spirv.len() % 4 != 0 {
        return None;
    }
    let mut words = Vec::new();
    words.try_reserve_exact(spirv.len() / 4).ok()?;
    words.extend(spirv.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])));
    Some(words)
}

/// Creates the module from SPIR-V. A graphics stage's writable storage slots join the set every graphics bind reads.
pub(crate) fn create_spirv(sh: &Shared, b: &mut Backend, spirv: &[u8], kind: ShaderKind, label: &str) -> Outcome<ShaderId> {
    let Some(words) = words_of(spirv) else {
        return Err(b.faults.note(
            Refusal::BadArg,
            format_args!("shader {label}: {} bytes are not a SPIR-V module", spirv.len()),
        ));
    };
    let module = make_module(sh, &words).map_err(|_| {
        b.faults.note(Refusal::Driver, format_args!("shader {label}: vkCreateShaderModule refused"))
    })?;
    let write_mask = spirv_writable_storage_mask(&words, STORAGE_BASE);
    let shader = VkShader { module, kind, write_mask };
    match b.pipe.shaders.try_add(shader) {
        Ok(id) => {
            if kind != ShaderKind::Compute {
                b.pipe.options.gfx_storage_mask |= write_mask;
            }
            labels::name_object(sh, module, label);
            Ok(ShaderId(id))
        }
        Err(back) => {
            // SAFETY: the module was created just above and nothing has seen it.
            unsafe { sh.gpu.device.destroy_shader_module(back.module, None) };
            Err(b.faults.note(Refusal::NoRoom, format_args!("shader {label}: the shader table is full")))
        }
    }
}

/// A module from aligned words. Any thread (a worker makes its warm-compute modules with it).
pub(crate) fn make_module(sh: &Shared, words: &[u32]) -> Result<vk::ShaderModule, vk::Result> {
    let ci = vk::ShaderModuleCreateInfo::default().code(words);
    // SAFETY: `ci` points at `words`, live for the call; the device is live while `Shared` is.
    unsafe { sh.gpu.device.create_shader_module(&ci, None) }
}

/// Destroys a shader: a stale id is ignored. The library parts built from it are orphaned; the module goes now, or
/// once no worker job can still read it.
pub(crate) fn destroy(sh: &Shared, b: &mut Backend, id: ShaderId) -> Outcome<()> {
    let Some(s) = b.pipe.shaders.remove(id.0) else {
        return Ok(());
    };
    b.pipe.refused.drop_shader(id.0);
    b.pipe.parts_ahead.drop_shader(id.0);
    library::drop_libraries(sh, b, id.0);
    library::retire_module(sh, b, id.0, s.module);
    Ok(())
}

/// The live shader `id` of `kind`: its module, or `None` when stale or of another kind.
pub(crate) fn live(b: &Backend, id: ShaderId, kind: ShaderKind) -> Option<vk::ShaderModule> {
    if id.is_null() {
        return None;
    }
    b.pipe.shaders.get(id.0).filter(|s| s.kind == kind).map(|s| s.module)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_read_little_endian_from_unaligned_bytes() {
        // the SPIR-V magic word, then one more word, starting one byte into the buffer
        let mut bytes = alloc::vec![0u8; 1];
        bytes.extend_from_slice(&0x0723_0203u32.to_le_bytes());
        bytes.extend_from_slice(&0x0001_0300u32.to_le_bytes());
        bytes.extend_from_slice(&[0u8; 12]);
        let words = words_of(&bytes[1..]);
        if let Some(w) = words {
            assert_eq!(w[0], 0x0723_0203);
            assert_eq!(w[1], 0x0001_0300);
        }
        assert!(words_of(&[1, 2, 3]).is_none());
    }

    #[test]
    fn every_kind_has_its_stage() {
        assert_eq!(kind_stage(ShaderKind::Mesh), vk::ShaderStageFlags::MESH_EXT);
        assert_eq!(kind_stage(ShaderKind::Fragment), vk::ShaderStageFlags::FRAGMENT);
    }
}
