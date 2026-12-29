//! What a pass asks of the device: [`PassDevice`], the object calls of `cx_vk::api` a pass makes (create and
//! destroy, the residency move-back check), so a pass is generic over it and its tests run against
//! [`crate::fake::FakeDevice`] with no GPU. Monomorphised, so the live path is a direct `api` call.
//!
//! Also the two shapes every pass keeps per object: [`Program`] (a pipeline the shim compiles for it) and
//! [`Made`] (why a create gave no id: room the shim can make, or a refusal it cannot).

use cx_vk::Device;
use cx_vk::api;
use cx_vk::device::interlude::Look;
use cx_vk::error::{Outcome, Refusal};
use cx_vk::types::{
    BufferDescFfi, BufferId, ImageDescFfi, ImageId, PipelineDescFfi, PipelineId, SamplerDescFfi, SamplerId,
    ShaderId, ShaderKind,
};

/// The device calls a pass makes. Every method is a game-thread call; a destroy of a dead id is ignored.
pub trait PassDevice {
    /// The identity a pass's state is keyed by: equal for the same open device, and forgotten through
    /// [`crate::forget_device`] before a later device can reuse it.
    fn key(&self) -> usize;
    fn buffer(&self, desc: &BufferDescFfi, label: &str, last_try: bool) -> Outcome<BufferId>;
    /// `alias` names an alias lane, or is empty for memory of its own.
    fn image(&self, desc: &ImageDescFfi, label: &str, alias: &str, last_try: bool) -> Outcome<ImageId>;
    fn sampler(&self, desc: &SamplerDescFfi) -> Outcome<SamplerId>;
    fn shader(&self, spirv: &[u8], kind: ShaderKind, label: &str) -> Outcome<ShaderId>;
    /// One refused that may be made later is a worker's: [`Refusal::NotYet`] while it tries that again and [`Refusal::Later`]
    /// until then ([`Refusal::ask_again`]). Any other refusal stands.
    fn pipeline(&self, desc: &PipelineDescFfi, label: &str) -> Outcome<PipelineId>;
    /// The same, but what takes the driver long is a worker's from the first: [`Refusal::NotYet`] until that is done.
    fn pipeline_ahead(&self, desc: &PipelineDescFfi, label: &str) -> Outcome<PipelineId>;
    /// Are pipelines linked from the parts of their stages? What takes long is then a stage's once, whatever it is drawn
    /// into.
    fn links(&self) -> bool;
    fn compute(&self, spirv: &[u8], label: &str) -> Outcome<PipelineId>;
    /// The same, answered as [`Self::pipeline_ahead`] does, but a refusal that stands is told once.
    fn compute_ahead(&self, spirv: &[u8], label: &str) -> Outcome<PipelineId>;
    fn drop_buffer(&self, id: BufferId);
    fn drop_image(&self, id: ImageId);
    fn drop_sampler(&self, id: SamplerId);
    fn drop_shader(&self, id: ShaderId);
    fn drop_pipeline(&self, id: PipelineId);
    /// The device's frame number, which a texture drawn is marked with; 0 when it cannot say.
    fn frame(&self) -> i64;
    /// Did any of `ids` move back to device memory (and so lose its contents) since `seen`?
    fn moved_back(&self, seen: &mut i32, ids: &[ImageId]) -> bool;
    /// The thread that goes on with a waiting picture while the game thread is busy can run ([`Self::show_on`]).
    fn shows_on(&self) -> bool;
    /// The frame being drawn shows `look` on the whole screen: it goes on by itself when the next frame is long in coming.
    fn show_on(&self, look: &Look<'_>);
    /// Writes `bytes` into mip 0, layer 0 of `id` now; false when refused (logged by `cx_vk`).
    fn upload(&self, id: ImageId, bytes: &[u8]) -> bool;
}

impl PassDevice for Device {
    fn frame(&self) -> i64 {
        api::res_move_back_checks(self).unwrap_or(0)
    }
    fn key(&self) -> usize {
        self as *const Device as usize
    }
    fn buffer(&self, desc: &BufferDescFfi, label: &str, last_try: bool) -> Outcome<BufferId> {
        api::buf_create(self, desc, label, last_try)
    }
    fn image(&self, desc: &ImageDescFfi, label: &str, alias: &str, last_try: bool) -> Outcome<ImageId> {
        api::img_create(self, desc, label, alias, last_try)
    }
    fn sampler(&self, desc: &SamplerDescFfi) -> Outcome<SamplerId> {
        api::smp_create(self, desc)
    }
    fn shader(&self, spirv: &[u8], kind: ShaderKind, label: &str) -> Outcome<ShaderId> {
        api::shd_create_spirv(self, spirv, kind, label)
    }
    fn pipeline(&self, desc: &PipelineDescFfi, label: &str) -> Outcome<PipelineId> {
        api::pipe_create(self, desc, label)
    }
    fn pipeline_ahead(&self, desc: &PipelineDescFfi, label: &str) -> Outcome<PipelineId> {
        api::pipe_create_async(self, desc, label)
    }
    fn links(&self) -> bool {
        api::pipe_libraries(self).unwrap_or(false)
    }
    fn compute(&self, spirv: &[u8], label: &str) -> Outcome<PipelineId> {
        api::pipe_create_compute_spirv(self, spirv, label)
    }
    fn compute_ahead(&self, spirv: &[u8], label: &str) -> Outcome<PipelineId> {
        api::pipe_create_compute_ahead(self, spirv, label)
    }
    fn drop_buffer(&self, id: BufferId) {
        if !id.is_null() {
            let _ = api::buf_destroy(self, id);
        }
    }
    fn drop_image(&self, id: ImageId) {
        if !id.is_null() {
            let _ = api::img_destroy(self, id);
        }
    }
    fn drop_sampler(&self, id: SamplerId) {
        if !id.is_null() {
            let _ = api::smp_destroy(self, id);
        }
    }
    fn drop_shader(&self, id: ShaderId) {
        if !id.is_null() {
            let _ = api::shd_destroy(self, id);
        }
    }
    fn drop_pipeline(&self, id: PipelineId) {
        if !id.is_null() {
            let _ = api::pipe_destroy(self, id);
        }
    }
    fn moved_back(&self, seen: &mut i32, ids: &[ImageId]) -> bool {
        api::res_moved_back(self, seen, ids).unwrap_or(false)
    }
    fn shows_on(&self) -> bool {
        api::swap_interlude_ready(self).unwrap_or(false)
    }
    fn show_on(&self, look: &Look<'_>) {
        let _ = api::swap_interlude_show(self, look);
    }
    fn upload(&self, id: ImageId, bytes: &[u8]) -> bool {
        api::img_upload(self, id, 0, 0, bytes).is_ok()
    }
}

/// Why a create gave no id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// The heap was full and this was not the last try: the shim evicts and records the pass again.
    Room,
    /// Refused for good on this device (logged by `cx_vk`).
    Refused,
}

impl Made {
    /// Sorts a refusal: `NoRoom` is room only before the last try, which may spill to system RAM instead.
    pub fn of(r: Refusal, last_try: bool) -> Self {
        if r == Refusal::NoRoom && !last_try { Made::Room } else { Made::Refused }
    }
}

/// A pipeline the shim compiles a pass: the shim owns text resolution and SPIR-V compilation (`.shd`
/// overrides, translation, the toolchain); the pass owns the pipeline made from the modules it is handed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Program {
    /// Not loaded yet: a record that needs it answers [`crate::status::NEED_PROGRAMS`] with its slot's bit.
    #[default]
    Wanted,
    /// The shim's text or the device refused it; the pass runs without it, or stands down when it cannot.
    /// A later load still tries (the shim's embedded fallback after an override failed).
    Refused,
    Ready(PipelineId),
}

impl Program {
    /// The pipeline, when ready.
    pub fn id(self) -> Option<PipelineId> {
        match self {
            Program::Ready(p) => Some(p),
            _ => None,
        }
    }

    /// Destroys the pipeline and wants it again.
    pub fn drop_on(&mut self, dev: &impl PassDevice) {
        if let Program::Ready(p) = *self {
            dev.drop_pipeline(p);
        }
        *self = Program::Wanted;
    }
}

/// What one program slot is: a full-screen graphics stage into one colour format, or a compute stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgramKind {
    /// Vertex and fragment modules, one colour target of this [`cx_vk::types::Format`] byte, one sample.
    Fullscreen(u8),
    Compute,
}

/// Makes `slot`'s pipeline from the shim's SPIR-V into `prog` (replacing a ready one). Fullscreen takes
/// `a` = vertex and `b` = fragment; compute takes `a` and an empty `b`. An empty `a` is the shim saying its
/// text was refused. The shader modules are destroyed once the pipeline exists: `cx_vk` retires a module only
/// after no link reads it. Returns 0 or a refusal code.
pub fn load_program(
    dev: &impl PassDevice,
    prog: &mut Program,
    kind: ProgramKind,
    a: &[u8],
    b: &[u8],
    label: &str,
) -> u8 {
    prog.drop_on(dev);
    let made = if a.is_empty() {
        Err(Refusal::BadArg)
    } else {
        match kind {
            ProgramKind::Compute => dev.compute(a, label),
            ProgramKind::Fullscreen(fmt) => fullscreen(dev, a, b, fmt, label),
        }
    };
    match made {
        Ok(p) => {
            *prog = Program::Ready(p);
            0
        }
        Err(r) => {
            *prog = Program::Refused;
            r.code()
        }
    }
}

fn fullscreen(dev: &impl PassDevice, vs: &[u8], fs: &[u8], fmt: u8, label: &str) -> Outcome<PipelineId> {
    if fs.is_empty() {
        return Err(Refusal::BadArg);
    }
    let v = dev.shader(vs, ShaderKind::Vertex, label)?;
    let f = match dev.shader(fs, ShaderKind::Fragment, label) {
        Ok(f) => f,
        Err(r) => {
            dev.drop_shader(v);
            return Err(r);
        }
    };
    let mut d = PipelineDescFfi { vs: v, fs: f, ..PipelineDescFfi::default() };
    d.targets.colors[0] = fmt;
    d.targets.color_count = 1;
    d.targets.samples = 1;
    let p = dev.pipeline(&d, label);
    dev.drop_shader(v);
    dev.drop_shader(f);
    p
}
