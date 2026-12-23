//! A stage a content author ships precompiled: `<resref>.shd` as SPIR-V, checked against the stage Alloy would have
//! compiled in its place. Only what can be read off the module itself is checked; its author owns the rest.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::alloy::tails::types::{
    SPIRV_ERR_ENTRY_NAME, SPIRV_ERR_EXEC_MODEL, SPIRV_ERR_HEADER_BOUND_SCHEMA, SPIRV_ERR_LENGTH, SPIRV_ERR_MAGIC,
    SPIRV_ERR_MALFORMED_STREAM, SPIRV_ERR_NO_SHADER_CAP, SPIRV_ERR_VERSION,
};
use crate::alloy::tails::{spirv_exec_model_for_stage, spirv_validate_module};
use crate::graphics::vk::glsl::translator::GlslOpaqueOut;
use crate::graphics::vk::glsl::types::{
    BIND_STORAGE_BLOCK, BIND_STORAGE_IMAGE, BIND_UNIFORM_BLOCK, VK_IMAGE_BASE, VK_SAMPLED_BASE, VK_STORAGE_BASE,
    VK_UNIFORM_BASE,
};
use crate::graphics::vk::spirv::{DEC_BINDING, DEC_DESCRIPTOR_SET, OP_DECORATE};

/// The stage a module stands in for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Fragment,
    Compute,
}

/// Where the toolchain lays `o` out in its set.
pub fn shifted(o: &GlslOpaqueOut) -> u32 {
    o.binding
        + match o.kind {
            BIND_UNIFORM_BLOCK => VK_UNIFORM_BASE,
            BIND_STORAGE_BLOCK => VK_STORAGE_BASE,
            BIND_STORAGE_IMAGE => VK_IMAGE_BASE,
            _ => VK_SAMPLED_BASE,
        }
}

/// The bindings `module` decorates on variables in set 0, which one with no set is in too, in the module's order.
pub fn bindings(module: &[u8]) -> Vec<u32> {
    let words: Vec<u32> = module.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let (mut bound, mut elsewhere): (Vec<(u32, u32)>, Vec<u32>) = (Vec::new(), Vec::new());
    let mut rest = words.get(5..).unwrap_or(&[]);
    while let Some(&head) = rest.first() {
        let n = (head >> 16) as usize;
        if n == 0 || n > rest.len() {
            break;
        }
        if let [_, id, what, value, ..] = rest[..n]
            && head & 0xffff == OP_DECORATE
        {
            match what {
                DEC_BINDING => match bound.iter_mut().find(|b| b.0 == id) {
                    Some(b) => b.1 = value,
                    None => bound.push((id, value)),
                },
                DEC_DESCRIPTOR_SET => {
                    elsewhere.retain(|&e| e != id);
                    if value != 0 {
                        elsewhere.push(id);
                    }
                }
                _ => {}
            }
        }
        rest = &rest[n..];
    }
    bound.into_iter().filter(|(id, _)| !elsewhere.contains(id)).map(|(_, b)| b).collect()
}

/// The first binding `module` decorates in set 0 that none of `opaques` names: a descriptor the host never writes, which
/// hangs the device rather than drawing a wrong picture.
pub fn unnamed(module: &[u8], opaques: &[GlslOpaqueOut]) -> Option<u32> {
    bindings(module).into_iter().find(|&b| !opaques.iter().any(|o| o.set == 0 && shifted(o) == b))
}

/// Why `module` cannot stand in for a stage of `kind` whose text declares `opaques`; `None` when it can.
pub fn refusal(module: &[u8], kind: Kind, opaques: &[GlslOpaqueOut]) -> Option<String> {
    let model = spirv_exec_model_for_stage(if kind == Kind::Fragment { 2 } else { 3 });
    let r = spirv_validate_module(module, model);
    if r.valid == 0 {
        let (a, b) = (r.detail0, r.detail1);
        return Some(match r.err_code {
            SPIRV_ERR_MAGIC => "it does not open with SPIR-V's magic word".into(),
            SPIRV_ERR_LENGTH => {
                format!("it is {} bytes -- a module is a whole number of words, header and all", module.len())
            }
            SPIRV_ERR_VERSION => format!("it is SPIR-V {a}.{b}, past the 1.6 Vulkan 1.3 accepts"),
            SPIRV_ERR_HEADER_BOUND_SCHEMA => "its header's id bound is zero or its schema word is not".into(),
            SPIRV_ERR_MALFORMED_STREAM => format!("its instruction stream is malformed at word {a}"),
            SPIRV_ERR_EXEC_MODEL => format!("its entry point is execution model {a}, not the {kind:?} stage's {b}"),
            SPIRV_ERR_ENTRY_NAME => "its entry point is not named \"main\", and Alloy enters at main".into(),
            SPIRV_ERR_NO_SHADER_CAP => "it declares no Shader capability".into(),
            _ => "it declares no entry point".into(),
        });
    }
    let b = unnamed(module, opaques)?;
    Some(format!("it decorates set 0 binding {b}, which no opaque the host binds names"))
}
