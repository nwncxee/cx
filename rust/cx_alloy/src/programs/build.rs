//! A program's translated text built into the modules a pass reflects and makes pipelines of. It is given text and takes no
//! resource chain, so it runs on any thread; a text that does not build is a value ([`BuildError`]).

use alloc::string::String;
use alloc::vec::Vec;

use cx_core::graphics::vk::glsl::GlslProgramOut;
use cx_host::platform::sync::SpinMutex;
use cx_vk::api::tc_compile;
use cx_vk::types::ShaderKind;

use super::slots::TakeFn;
use crate::reflect::{LooseFfi, OpaqueFfi, Source, Span};

/// Turns one stage into SPIR-V, or says why not.
pub trait Compiler {
    fn compile(&self, text: &str, name: &str, kind: ShaderKind) -> Result<Vec<u8>, String>;
}

/// The shipped compiler, over its module cache. A stage no cache holds puts the shim's notice up first ([`set_notice`]).
pub struct Shaderc;

impl Compiler for Shaderc {
    fn compile(&self, text: &str, name: &str, kind: ShaderKind) -> Result<Vec<u8>, String> {
        let mut r = tc_compile(text, name, kind, true);
        if r.notice_owed {
            let notice = SHIM.lock().notice;
            if let Some(f) = notice {
                // SAFETY: the shim registered it for the process; no lock is held
                unsafe { f() };
            }
            r = tc_compile(text, name, kind, false);
        }
        if r.spirv.is_empty() { Err(r.error) } else { Ok(r.spirv) }
    }
}

/// Tells the shim that a compile is about to hold the calling thread up, so it can say so on screen.
pub type NoticeFn = unsafe extern "C" fn();

/// What the shim registered.
pub(super) struct ShimState {
    notice: Option<NoticeFn>,
    /// Takes each program in place of its pass; `None` in the client.
    pub(super) taker: Option<TakeFn>,
}

pub(super) static SHIM: SpinMutex<ShimState> = SpinMutex::new(ShimState { notice: None, taker: None });

/// Registers the shim's notice, for the process.
pub fn set_notice(f: NoticeFn) {
    SHIM.lock().notice = Some(f);
}

/// Why a text gave no modules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// It has no Vulkan form.
    Text(String),
    /// The compiler refused a stage: the vertex stage's reason when both were.
    Compile(String),
}

/// The two modules with what the translator says they declare.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Built {
    pub vs: Vec<u8>,
    pub fs: Vec<u8>,
    loose: Vec<LooseFfi>,
    opaques: Vec<OpaqueFfi>,
    names: String,
}

impl Built {
    /// It as a pass loads one, under `label`.
    pub fn source<'a>(&'a self, label: &'a str) -> Source<'a> {
        Source { vs: &self.vs, fs: &self.fs, loose: &self.loose, opaques: &self.opaques, names: self.names.as_bytes(), label }
    }

    fn name(&mut self, s: &str) -> Span {
        let at = self.names.len() as u32;
        self.names.push_str(s);
        Span { at, len: s.len() as u32 }
    }

    /// The declarations of `t`.
    fn declare(&mut self, t: &GlslProgramOut) {
        for l in &t.loose {
            // `[4]`: the translator has worked the length out
            let count = l.array.trim_matches(['[', ']']).parse().unwrap_or(1);
            let (name, ty) = (self.name(&l.name), self.name(&l.ty));
            self.loose.push(LooseFfi { name, ty, count });
        }
        for o in &t.opaques {
            let (name, ty) = (self.name(&o.name), self.name(&o.ty));
            self.opaques.push(OpaqueFfi { name, ty, set: o.set, binding: o.binding, kind: o.kind, _pad: [0; 3] });
        }
    }
}

/// Builds `t`'s vertex and fragment stages, named `vk <name> vs` and `vk <name> fs`. Any thread.
pub fn build(t: &GlslProgramOut, name: &str, with: &dyn Compiler) -> Result<Built, BuildError> {
    if let Some(e) = &t.error {
        return Err(BuildError::Text(e.clone()));
    }
    let one = |text: &str, end: &str, kind| {
        with.compile(&text.replace("gl_VertexID", "gl_VertexIndex"), &alloc::format!("vk {name} {end}"), kind)
    };
    // both are compiled whatever the first one's fate, so a second build of either finds it cached
    let (vs, fs) = (one(&t.vs, "vs", ShaderKind::Vertex), one(&t.fs, "fs", ShaderKind::Fragment));
    let mut b = Built { vs: vs.map_err(BuildError::Compile)?, fs: fs.map_err(BuildError::Compile)?, ..Built::default() };
    b.declare(t);
    Ok(b)
}
