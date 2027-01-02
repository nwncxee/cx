//! A program's translated text built into the modules a pass reflects and makes pipelines of. It is given text and takes no
//! resource chain, so it runs on any thread; a text that does not build is a value ([`BuildError`]).

use alloc::string::String;
use alloc::vec::Vec;

use cx_core::graphics::vk::glsl::GlslProgramOut;
use cx_host::platform::clock::monotonic_secs_f64;
use cx_host::platform::sync::SpinMutex;
use cx_host::services::alloy::load_builds;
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
        let from = monotonic_secs_f64();
        let mut r = tc_compile(text, name, kind, true);
        if r.notice_owed {
            tell();
            r = tc_compile(text, name, kind, false);
        }
        load_builds::built_here((monotonic_secs_f64() - from) * 1000.0, format_args!("shader {name}"));
        if r.spirv.is_empty() { Err(r.error) } else { Ok(r.spirv) }
    }
}

/// Puts the shim's notice up. Game thread.
pub(super) fn tell() {
    let notice = SHIM.lock().notice;
    if let Some(f) = notice {
        // SAFETY: the shim registered it for the process; no lock is held
        unsafe { f() };
    }
}

/// [`Shaderc`] for a thread that is not the game's: nobody is told of a compile, since none waits for it.
pub struct Quiet;

impl Compiler for Quiet {
    fn compile(&self, text: &str, name: &str, kind: ShaderKind) -> Result<Vec<u8>, String> {
        let r = tc_compile(text, name, kind, false);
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

impl BuildError {
    /// What a log line ends in.
    pub(super) fn said(&self) -> String {
        let (what, why) = match self {
            Self::Text(w) => ("translate", w),
            Self::Compile(w) => ("compile", w),
        };
        alloc::format!("did not {what} -- {why}")
    }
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
            let count = l.count();
            let (name, ty) = (self.name(&l.name), self.name(&l.ty));
            self.loose.push(LooseFfi { name, ty, count });
        }
        for o in &t.opaques {
            let (name, ty) = (self.name(&o.name), self.name(&o.ty));
            self.opaques.push(OpaqueFfi { name, ty, set: o.set, binding: o.binding, kind: o.kind, _pad: [0; 3] });
        }
    }
}

/// A stage's SPIR-V.
pub type Module = (ShaderKind, Vec<u8>);

/// Compiles every stage `t` has, and the geometry stage `geom` when there is one, named `vk <name> vs` and so on. Any
/// thread.
pub fn stages(t: &GlslProgramOut, geom: &str, name: &str, with: &dyn Compiler) -> Result<Vec<Module>, BuildError> {
    if let Some(e) = &t.error {
        return Err(BuildError::Text(e.clone()));
    }
    let one = |text: &str, end: &str, kind| {
        with.compile(text, &alloc::format!("vk {name} {end}"), kind).map(|m| (kind, m))
    };
    let respelt = |text: &str, end, kind| one(&text.replace("gl_VertexID", "gl_VertexIndex"), end, kind);
    let mut made = Vec::new();
    // all are compiled whatever the first one's fate, so a second build of any finds it cached
    if t.ts.is_empty() {
        made.push(respelt(&t.vs, "vs", ShaderKind::Vertex));
    } else {
        made.push(one(&t.ts, "ts", ShaderKind::Task));
        made.push(one(&t.ms, "ms", ShaderKind::Mesh));
    }
    made.push(respelt(&t.fs, "fs", ShaderKind::Fragment));
    if !geom.is_empty() {
        made.push(respelt(geom, "gs", ShaderKind::Geometry));
    }
    made.into_iter().collect::<Result<_, _>>().map_err(BuildError::Compile)
}

/// [`stages`] of a pair, as a pass reflects them.
pub fn build(t: &GlslProgramOut, name: &str, with: &dyn Compiler) -> Result<Built, BuildError> {
    let mut b = Built::default();
    for (kind, module) in stages(t, "", name, with)? {
        *(if kind == ShaderKind::Fragment { &mut b.fs } else { &mut b.vs }) = module;
    }
    b.declare(t);
    Ok(b)
}
