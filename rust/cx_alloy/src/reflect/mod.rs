//! Programs built from content-overridable `.shd` texts whose uniforms are found by reflection. A pass whose stage a hak
//! or NWSync may replace keeps one [`Slot`] per stage; `crate::programs` resolves the text (override or embedded),
//! translates and compiles it, and hands the two SPIR-V modules with the translator's declarations to [`Slot::load`].
//!
//! **Safe against an override that changes the layout.** The \`CxLoose\` block is reflected here, from the very
//! modules the pipelines are built from, so an offset can never disagree with the module. A pass resolves each
//! name it writes to a [\`Loc\`] after every load (a copy of that member's offset, size and stride, or none), and
//! every write is bounds-checked against the block it lands in (\`loose_member_span\`), so even a stale [\`Loc\`]
//! writes nothing outside it.
//!
//! **Cheap per frame.** Names are looked up once per load; a frame's writes are offset copies into the
//! program's own block, which [\`Reflected::fill\`] uploads into the pass's [\`UniformArena\`] (one
//! \`update_buffer\`); the bindings come from a plan made at load (binding, role, 3D-ness per sampler), so a draw
//! walks a short array and allocates nothing. Pipelines are made on first use per (format, blend) and kept.
//!
//! The push tail is not reflected: the host declares it, so a pass pushes its own \`#[repr(C)]\`
//! tail struct with [\`push_tail\`], mirrored member for member by the shim's declaration.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use bytemuck::{Pod, Zeroable};
use cx_core::graphics::vk::glsl::GlslLooseOut;
use cx_core::graphics::vk::glsl::loose_block::{loose_array_stride, loose_block_align_bytes, loose_is_int_kind};
use cx_core::graphics::vk::glsl::types::{
    BIND_SAMPLED, BIND_STORAGE_BLOCK, BIND_STORAGE_IMAGE, BIND_UNIFORM_BLOCK, GLSL_LOOSE_BINDING, GLSL_PUSH_TAIL_AT,
    VK_UNIFORM_BASE,
};
use cx_core::graphics::vk::spirv::{
    LooseMemberDesc, MemberLayout, STORAGE_UNIFORM, loose_member_span, reflect_block,
};
use cx_host::platform::sync::SpinMutex;
use cx_host::runtime::log::global_always;
use cx_vk::error::{Outcome, Refusal};
use cx_vk::execute::encode::{Bindings, Encoder};
use cx_vk::pipeline::layout::{IMAGE_SLOTS, SAMPLED_SLOTS, UNIFORM_SLOTS};
use cx_vk::types::{
    AttachmentBlend, BlendFactor, BufferBinding, BufferDescFfi, BufferId, BufferUse, ColorAttachment, ImageBinding,
    ImageId, LoadOp, MemoryKind, PipelineDescFfi, PipelineId, Rect, SamplerId, ShaderId, ShaderKind, StoreOp,
};

use crate::device::{Made, PassDevice};

/// The engine uniform block's slot (C# \`UboSlots.Engine\`): a program that reads it draws only with it bound.
pub const ENGINE_SLOT: u32 = 2;
/// The impulses block's slot (C# \`UboSlots.Impulses\`).
pub const IMPULSES_SLOT: u32 = 5;
/// The loose block's slot (C# \`UboSlots.Loose\`).
pub const LOOSE_SLOT: u32 = GLSL_LOOSE_BINDING;

/// What [\`Slot::load\`]'s \`role_of\` answers for a sampler the pass does not name: it binds a stand-in.
pub const NO_ROLE: u8 = u8::MAX;

/// A name or type inside [\`Source::names\`]: \`len\` UTF-8 bytes from \`at\`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct Span {
    pub at: u32,
    pub len: u32,
}

/// One loose uniform the translator gathered into \`CxLoose\`, in its order: the member index reflection reads it by
/// is its place in [`Source::loose`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct LooseFfi {
    /// The declared name, as the pass resolves it.
    pub name: Span,
    /// The GLSL type (\`float\`, \`ivec2\`, ...): an integer kind stores ints.
    pub ty: Span,
    /// Elements: 1 for a scalar, the array length otherwise.
    pub count: i32,
}

/// One sampler, image or block either stage declares (C# `VkOpaque`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct OpaqueFfi {
    pub name: Span,
    /// The GLSL type: \`sampler3D\` binds the 3D stand-in when its role has no image.
    pub ty: Span,
    pub set: u32,
    /// The logical binding (\`layout(binding)\`), before the toolchain's per-kind base.
    pub binding: u32,
    /// \`cx_core::graphics::vk::glsl::types::BIND_*\`.
    pub kind: u8,
    pub _pad: [u8; 3],
}

/// What the shim hands over for one program.
#[derive(Clone, Copy, Debug)]
pub struct Source<'a> {
    /// The vertex module; empty when the shim's text did not translate or compile.
    pub vs: &'a [u8],
    pub fs: &'a [u8],
    pub loose: &'a [LooseFfi],
    pub opaques: &'a [OpaqueFfi],
    /// Every name and type [\`Span\`] points into.
    pub names: &'a [u8],
    pub label: &'a str,
}

/// One member of a program's loose block as whoever holds its layout hands it over: its name in a blob, its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct LooseField {
    pub name: Span,
    pub offset: i32,
    pub bytes: i32,
    /// Bytes from one element to the next, 0 for no array.
    pub stride: i32,
    /// 1 when GLSL declares it of an integer kind.
    pub ints: u32,
}

/// The names whose mismatch was said, whichever program's fill made it.
static MISMATCH_SAID: SpinMutex<Vec<String>> = SpinMutex::new(Vec::new());

/// Is this the first mismatched write into a member called `name` this session? Cold but for an author's override that
/// retypes a member, which asks at every fill and allocates once.
pub(crate) fn mismatch_first_said(name: &str) -> bool {
    let mut said = MISMATCH_SAID.lock();
    let first = !said.iter().any(|s| s == name);
    if first {
        said.push(String::from(name));
    }
    first
}

/// A program's loose block alone: its members by name, and the bytes a fill writes.
pub struct Loose {
    label: String,
    /// The names blob as handed over; [`Member::name`] points into it.
    names: String,
    members: Vec<Member>,
    /// The block a frame fills, 16-byte rounded; empty when no stage kept it.
    block: Vec<u8>,
    stats: Stats,
    /// A program of the table's or the shim's: a mismatched write is said once per name and session, not once per program.
    shim: bool,
}

impl Loose {
    /// The block of a program whose layout the shim holds: `bytes` of it, its `fields` named in `names`. `None` for a name
    /// outside the blob.
    pub fn of_shim(label: &str, names: &str, fields: &[LooseField], bytes: usize) -> Option<Self> {
        let mut members = Vec::with_capacity(fields.len());
        for f in fields {
            text(names, f.name)?;
            let desc = LooseMemberDesc { offset: f.offset, bytes: f.bytes, stride: f.stride, ints: u8::from(f.ints != 0) };
            members.push(Member { name: f.name, desc });
        }
        Some(Self {
            label: String::from(label),
            names: String::from(names),
            members,
            block: vec![0; bytes],
            stats: Stats::default(),
            shim: true,
        })
    }

    /// The block of a program that declares `loose`, each uniform at its place in `members`, `bytes` in all; one without
    /// members for a program whose modules keep none.
    pub fn of(label: &str, loose: &[GlslLooseOut], members: &[MemberLayout], bytes: i32) -> Option<Self> {
        let (mut names, mut fields) = (String::new(), Vec::with_capacity(members.len()));
        for (l, m) in loose.iter().zip(members).filter(|_| bytes > 0) {
            fields.push(LooseField {
                name: Span { at: names.len() as u32, len: l.name.len() as u32 },
                offset: m.offset,
                bytes: m.size,
                stride: loose_array_stride(m.size, l.count()),
                ints: u32::from(loose_is_int_kind(l.ty.as_bytes())),
            });
            names.push_str(&l.name);
        }
        Self::of_shim(label, &names, &fields, bytes.max(0) as usize)
    }

    /// Its members in the order declared, each by its name. Cold.
    pub fn members(&self) -> impl Iterator<Item = (&str, LooseMemberDesc)> {
        self.members.iter().map(|m| (text(&self.names, m.name).unwrap_or(""), m.desc))
    }

    /// The block's size.
    pub fn bytes(&self) -> usize {
        self.block.len()
    }

    /// `name`'s place, or [`Loc::NONE`]. Cold: names are resolved once per program.
    pub fn loc(&self, name: &str) -> Loc {
        for (i, m) in self.members.iter().enumerate() {
            if text(&self.names, m.name) == Some(name) {
                return Loc { desc: m.desc, member: i as u16 };
            }
        }
        Loc::NONE
    }

    /// The block zeroed and filled by `write`.
    pub fn write(&mut self, write: impl FnOnce(&mut Block<'_>)) -> &[u8] {
        self.block.fill(0);
        self.rewrite(write)
    }

    /// The block as the last fill left it, with what `write` changes.
    pub fn rewrite(&mut self, write: impl FnOnce(&mut Block<'_>)) -> &[u8] {
        let mut b = Block {
            bytes: &mut self.block,
            stats: &mut self.stats,
            names: &self.names,
            members: &self.members,
            label: &self.label,
            shim: self.shim,
        };
        write(&mut b);
        &self.block
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }
}

/// Where a loose member sits in the block of the program it was resolved on, or nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loc {
    desc: LooseMemberDesc,
    member: u16,
}

impl Loc {
    /// A name the block lacks (an opaque, a term the stage optimised out, a text that does not declare it):
    /// writes to it land nowhere, uncounted.
    pub const NONE: Loc = Loc { desc: LooseMemberDesc { offset: -1, bytes: 0, stride: 0, ints: 0 }, member: u16::MAX };

    pub fn found(self) -> bool {
        self.desc.offset >= 0
    }

    /// Where in the block it starts, when a value of `bytes` bytes fits there.
    pub fn at(self, bytes: i32) -> Option<usize> {
        if self.desc.bytes < bytes { None } else { usize::try_from(self.desc.offset).ok() }
    }
}

impl Default for Loc {
    fn default() -> Self {
        Self::NONE
    }
}

/// How a draw's colour meets the target (C# \`PostChainVk.Blend\`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Blend {
    /// Replaces.
    #[default]
    None = 0,
    /// Adds, colour and alpha (bloom's upsample).
    Add = 1,
    /// Source over by source alpha.
    Over = 2,
    /// The colour adds onto the target scaled by the source alpha; the target's alpha is kept (sky fog).
    Fog = 3,
    /// The target scaled by the source alpha, the source by what is left, colour and alpha: a weighted-blended mean
    /// whose alpha is the revealage (the OIT composite).
    Reveal = 4,
    /// Coverage over coverage, `src + dst * (1 - src)` per channel: the reactive mask's blend, which two effects on
    /// one pixel cannot take past 1.
    Cover = 5,
    /// The source's alpha takes the target's place; the target's colour is kept.
    Alpha = 6,
}

/// The attachment state [\`Blend\`] stands for.
pub fn blend_state(b: Blend) -> AttachmentBlend {
    let on = |s: BlendFactor, d: BlendFactor, sa: BlendFactor, da: BlendFactor| AttachmentBlend {
        enable: 1,
        src_rgb: s as u8,
        dst_rgb: d as u8,
        src_a: sa as u8,
        dst_a: da as u8,
        ..AttachmentBlend::default()
    };
    match b {
        Blend::None => AttachmentBlend::default(),
        Blend::Add => on(BlendFactor::One, BlendFactor::One, BlendFactor::One, BlendFactor::One),
        Blend::Over => on(
            BlendFactor::SrcAlpha,
            BlendFactor::OneMinusSrcAlpha,
            BlendFactor::SrcAlpha,
            BlendFactor::OneMinusSrcAlpha,
        ),
        Blend::Fog => on(BlendFactor::One, BlendFactor::SrcAlpha, BlendFactor::Zero, BlendFactor::One),
        Blend::Reveal => on(
            BlendFactor::OneMinusSrcAlpha,
            BlendFactor::SrcAlpha,
            BlendFactor::OneMinusSrcAlpha,
            BlendFactor::SrcAlpha,
        ),
        Blend::Cover => {
            on(BlendFactor::One, BlendFactor::OneMinusSrcColor, BlendFactor::One, BlendFactor::OneMinusSrcColor)
        }
        Blend::Alpha => on(BlendFactor::Zero, BlendFactor::One, BlendFactor::One, BlendFactor::Zero),
    }
}

/// Writes counted since the program loaded: \`dropped\` past their member or the block, \`mismatched\` of the other
/// kind (an int into a float member or back), each converted and the first said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub dropped: u64,
    pub mismatched: u64,
    said: bool,
}

#[derive(Clone, Copy, Debug)]
struct Member {
    name: Span,
    desc: LooseMemberDesc,
}

#[derive(Clone, Copy, Debug)]
struct Sampled {
    binding: u32,
    role: u8,
    dim3: bool,
}

/// A second colour target a draw writes beside the first, at location 1: loaded and stored, under its own blend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Beside {
    pub image: ImageId,
    /// The image's [`cx_vk::types::Format`].
    pub fmt: u8,
    pub blend: Blend,
}

/// A pipeline made for one (format, blend) and its [`Beside`] target's; `key` 0 is an empty entry.
#[derive(Clone, Copy, Debug, Default)]
struct Pipe {
    key: u32,
    id: PipelineId,
}

/// Pipelines kept per program: a post stage draws into one or two formats under one blend.
const PIPES: usize = 4;

/// One loaded program: its modules, its reflected block and bind plan, and the pipelines made from it.
pub struct Reflected {
    loose: Loose,
    vs: ShaderId,
    fs: ShaderId,
    sampled: Vec<Sampled>,
    storage_images: Vec<u32>,
    /// The storage blocks set 0 declares, by binding.
    storage_blocks: Vec<u32>,
    engine: bool,
    impulses: bool,
    /// The other uniform blocks the stages declare (a probe's harmonics), by binding.
    blocks: Vec<u32>,
    pipes: [Pipe; PIPES],
    /// The entry a full cache replaces next.
    evict: usize,
}

/// Why a draw drew nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// The device refused the pipeline (said once per format and blend).
    NoPipeline,
    /// The device refused the pipeline and builds it again by itself: ask again, nothing stands.
    NotYet,
    /// The program reads the engine block and none was handed in.
    NoEngine,
}

impl Skip {
    /// What a pass answers in its "skipped" byte: [`SKIP_WAITS`] for a draw to ask for again, [`SKIP_STANDS`] for
    /// one whose refusal stands.
    pub fn code(self) -> u8 {
        if self == Self::NotYet { SKIP_WAITS } else { SKIP_STANDS }
    }
}

/// A draw sat out for good: its pipeline or its block was refused.
pub const SKIP_STANDS: u8 = 1;
/// A draw sat this frame out: the device builds its pipeline again.
pub const SKIP_WAITS: u8 = 2;

/// What one draw samples and reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct Inputs<'a> {
    /// The image and sampler per role \`role_of\` answered at load. A null image, a role past the end and
    /// [\`NO_ROLE\`] bind the stand-in through \`fallback\`.
    pub roles: &'a [(ImageId, SamplerId)],
    /// The stand-ins a sampler with nothing to read binds: \`[2D, 3D]\`.
    pub stand_in: [ImageId; 2],
    pub fallback: SamplerId,
    /// Sampled images by binding that win over the role (the native stage's own images for a hosted stage).
    pub own: &'a [ImageBinding],
    /// Storage images by binding; only those the program declares bind.
    pub storage_images: &'a [ImageBinding],
    pub storage: Option<BufferBinding>,
    pub engine: Option<BufferBinding>,
    pub impulses: Option<BufferBinding>,
    /// A second target the draw writes (`None`: one target).
    pub beside: Option<Beside>,
    /// The other uniform blocks by slot; one the program declares and this lacks binds `zero_ubo` (unless null).
    pub blocks: &'a [BufferBinding],
    pub zero_ubo: BufferId,
}

/// SPIR-V bytes as words, or \`None\` off a word.
fn words(b: &[u8]) -> Option<Vec<u32>> {
    if b.len() % 4 != 0 {
        return None;
    }
    Some(b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

fn text(names: &str, s: Span) -> Option<&str> {
    let at = s.at as usize;
    names.get(at..at.checked_add(s.len as usize)?)
}

impl Reflected {
    /// Builds the program from \`src\`: reflects \`CxLoose\` (fragment module first, as C#), plans the bindings with
    /// \`role_of\`, and makes the two modules the pipelines are later made from. A refusal destroys what it made.
    pub fn load(dev: &impl PassDevice, src: &Source<'_>, role_of: impl Fn(&str) -> u8) -> Outcome<Self> {
        Self::load_with(dev, src, |name, _| role_of(name))
    }

    /// [`Self::load`] for a pass whose roles hang on the binding as well as the name.
    pub fn load_with(dev: &impl PassDevice, src: &Source<'_>, role_of: impl Fn(&str, u32) -> u8) -> Outcome<Self> {
        if src.vs.is_empty() || src.fs.is_empty() {
            return Err(Refusal::BadArg);
        }
        let names = core::str::from_utf8(src.names).map_err(|_| Refusal::BadArg)?;
        let (vw, fw) = (words(src.vs).ok_or(Refusal::BadArg)?, words(src.fs).ok_or(Refusal::BadArg)?);
        for l in src.loose {
            text(names, l.name).ok_or(Refusal::BadArg)?;
            text(names, l.ty).ok_or(Refusal::BadArg)?;
        }
        let mut members = Vec::new();
        let mut block = Vec::new();
        if !src.loose.is_empty() {
            let mut out = vec![MemberLayout { offset: 0, size: 0 }; src.loose.len()];
            let at = VK_UNIFORM_BASE + GLSL_LOOSE_BINDING;
            let mut r = reflect_block(&fw, STORAGE_UNIFORM, 0, at, src.loose.len(), &mut out);
            if r.found == 0 {
                r = reflect_block(&vw, STORAGE_UNIFORM, 0, at, src.loose.len(), &mut out);
            }
            let bytes = loose_block_align_bytes(r.block_bytes);
            if r.found != 0 && bytes > 0 {
                block = vec![0u8; bytes as usize];
                for (l, m) in src.loose.iter().zip(&out) {
                    let ty = text(names, l.ty).unwrap_or("");
                    let desc = LooseMemberDesc {
                        offset: m.offset,
                        bytes: m.size,
                        stride: loose_array_stride(m.size, l.count),
                        ints: u8::from(loose_is_int_kind(ty.as_bytes())),
                    };
                    members.push(Member { name: l.name, desc });
                }
            }
        }
        let (mut sampled, mut storage_images, mut engine, mut impulses) = (Vec::new(), Vec::new(), false, false);
        let mut storage_blocks = Vec::new();
        let mut blocks = Vec::new();
        for o in src.opaques {
            let name = text(names, o.name).ok_or(Refusal::BadArg)?;
            let ty = text(names, o.ty).ok_or(Refusal::BadArg)?;
            if o.set != 0 {
                continue;
            }
            match o.kind {
                BIND_SAMPLED if o.binding < SAMPLED_SLOTS => {
                    sampled.push(Sampled { binding: o.binding, role: role_of(name, o.binding), dim3: ty == "sampler3D" });
                }
                BIND_STORAGE_IMAGE if o.binding < IMAGE_SLOTS => storage_images.push(o.binding),
                BIND_UNIFORM_BLOCK => {
                    engine |= o.binding == ENGINE_SLOT;
                    impulses |= o.binding == IMPULSES_SLOT;
                    let other = ![LOOSE_SLOT, ENGINE_SLOT, IMPULSES_SLOT].contains(&o.binding);
                    if other && o.binding < UNIFORM_SLOTS && !blocks.contains(&o.binding) {
                        blocks.push(o.binding);
                    }
                }
                BIND_STORAGE_BLOCK => storage_blocks.push(o.binding),
                BIND_SAMPLED | BIND_STORAGE_IMAGE => {}
                _ => return Err(Refusal::BadArg),
            }
        }
        let vs = dev.shader(src.vs, ShaderKind::Vertex, src.label)?;
        let fs = match dev.shader(src.fs, ShaderKind::Fragment, src.label) {
            Ok(f) => f,
            Err(r) => {
                dev.drop_shader(vs);
                return Err(r);
            }
        };
        Ok(Self {
            loose: Loose {
                label: String::from(src.label),
                names: String::from(names),
                members,
                block,
                stats: Stats::default(),
                shim: false,
            },
            vs,
            fs,
            sampled,
            storage_images,
            storage_blocks,
            engine,
            impulses,
            blocks,
            pipes: [Pipe::default(); PIPES],
            evict: 0,
        })
    }

    /// Destroys the modules and every pipeline. \`cx_vk\` retires each only after no submitted frame reads it.
    pub fn destroy(&mut self, dev: &impl PassDevice) {
        for p in &mut self.pipes {
            dev.drop_pipeline(p.id);
            *p = Pipe::default();
        }
        dev.drop_shader(self.vs);
        dev.drop_shader(self.fs);
        self.vs = ShaderId::NULL;
        self.fs = ShaderId::NULL;
    }

    /// \`name\`'s place in this program's block, or [\`Loc::NONE\`]. Cold: a pass resolves its names after each load.
    pub fn loc(&self, name: &str) -> Loc {
        self.loose.loc(name)
    }

    pub fn label(&self) -> &str {
        &self.loose.label
    }

    /// The block's bytes (0: the program reads no loose uniform).
    pub fn block_bytes(&self) -> usize {
        self.loose.block.len()
    }

    /// Does the program read the engine uniform block?
    pub fn reads_engine(&self) -> bool {
        self.engine
    }

    pub fn stats(&self) -> Stats {
        self.loose.stats
    }

    /// Zeroes the block, lets \`write\` fill it, and appends it to \`arena\`: the binding a draw reads it through,
    /// \`Ok(None)\` for a program with no block (\`write\` is not called), \`Err(())\` when the arena is full (the draw
    /// must sit out rather than read another draw's block).
    #[allow(clippy::result_unit_err)]
    pub fn fill(&mut self, e: &mut Encoder, arena: &mut UniformArena, write: impl FnOnce(&mut Block<'_>)) -> Result<Option<BufferBinding>, ()> {
        if self.loose.block.is_empty() {
            return Ok(None);
        }
        arena.put(e, LOOSE_SLOT, self.loose.write(write)).map(Some).ok_or(())
    }

    /// Zeroes the block and lets `write` fill it, for a pass that stages blocks in its own buffer: the block's
    /// bytes (empty for a program with no block, and `write` is not called).
    pub fn write_block(&mut self, write: impl FnOnce(&mut Block<'_>)) -> &[u8] {
        if self.loose.block.is_empty() {
            return &[];
        }
        self.loose.write(write)
    }

    /// Each sampled binding set 0 declares, with the role `role_of` gave it at load and whether it is 3D.
    pub fn sampled(&self) -> impl Iterator<Item = (u32, u8, bool)> + '_ {
        self.sampled.iter().map(|s| (s.binding, s.role, s.dim3))
    }

    /// Does set 0 declare a storage block at `binding`?
    pub fn declares_storage(&self, binding: u32) -> bool {
        self.storage_blocks.contains(&binding)
    }

    /// The pipeline into one `fmt` target under `blend`, made on first ask. [`Skip::NoPipeline`] when the device
    /// refused it (said, and not asked again until the program reloads), [`Skip::NotYet`] when it tries it again (asked
    /// at the next call).
    pub fn pipe(&mut self, dev: &impl PassDevice, fmt: u8, blend: Blend) -> Result<PipelineId, Skip> {
        self.pipe_beside(dev, fmt, blend, None)
    }

    /// [`Self::pipe`] with a second target of `beside`'s format under its blend.
    pub fn pipe_beside(
        &mut self,
        dev: &impl PassDevice,
        fmt: u8,
        blend: Blend,
        beside: Option<(u8, Blend)>,
    ) -> Result<PipelineId, Skip> {
        let (bf, bb) = beside.map_or((0, 0), |(f, b)| (u32::from(f), b as u32));
        let key = 1 << 31 | bb << 24 | bf << 16 | (blend as u32) << 8 | u32::from(fmt);
        if let Some(p) = self.pipes.iter().find(|p| p.key == key) {
            return if p.id.is_null() { Err(Skip::NoPipeline) } else { Ok(p.id) };
        }
        let mut d = PipelineDescFfi { vs: self.vs, fs: self.fs, ..PipelineDescFfi::default() };
        d.targets.colors[0] = fmt;
        d.targets.color_count = 1;
        d.targets.samples = 1;
        d.blend[0] = blend_state(blend);
        if let Some((f, b)) = beside {
            d.targets.colors[1] = f;
            d.targets.color_count = 2;
            d.blend[1] = blend_state(b);
        }
        let id = match dev.pipeline(&d, &self.loose.label) {
            Ok(id) => id,
            Err(e) if e.ask_again() => return Err(Skip::NotYet),
            Err(_) => {
                global_always(&format!(
                    "reflected program {}: the device REFUSED its pipeline into format {fmt} under {blend:?} (logged \
                     above) -- that draw sits out",
                    self.loose.label
                ));
                PipelineId::NULL
            }
        };
        let at = match self.pipes.iter().position(|p| p.key == 0) {
            Some(i) => i,
            None => {
                let i = self.evict;
                self.evict = (i + 1) % PIPES;
                dev.drop_pipeline(self.pipes[i].id);
                i
            }
        };
        self.pipes[at] = Pipe { key, id };
        if id.is_null() { Err(Skip::NoPipeline) } else { Ok(id) }
    }

    /// One full-screen triangle into \`into\` (\`fmt\`) at \`rect\`, and into \`t.beside\` when given, reading
    /// \`block\` and the images of \`t\` as the plan made at load binds them. Answers the sets bound (1).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        dev: &impl PassDevice,
        e: &mut Encoder,
        into: ImageId,
        fmt: u8,
        blend: Blend,
        load: LoadOp,
        rect: Rect,
        block: Option<BufferBinding>,
        t: &Inputs<'_>,
    ) -> Result<i32, Skip> {
        if self.engine && t.engine.is_none() {
            return Err(Skip::NoEngine);
        }
        let pipe = self.pipe_beside(dev, fmt, blend, t.beside.map(|b| (b.fmt, b.blend)))?;
        let mut colors = [ColorAttachment {
            image: into,
            load: load as u8,
            store: StoreOp::Store as u8,
            clear: [0.0, 0.0, 0.0, 1.0],
            ..ColorAttachment::default()
        }; 2];
        let nc = match t.beside {
            Some(b) => {
                colors[1] = ColorAttachment { image: b.image, load: LoadOp::Load as u8, ..colors[0] };
                2
            }
            None => 1,
        };
        e.begin_render_pass(&colors[..nc], None);
        e.set_pipeline(pipe);
        e.set_viewport(rect);
        self.bind_set(e, block, t);
        e.draw(3, 1, 0, 0);
        e.end_render_pass();
        Ok(1)
    }

    /// A pipeline of this program's two modules under a pass's own `d` (depth, samples, targets, blends; its modules
    /// are replaced): made fresh, outside the cache [`Self::pipe`] keeps, so the pass owns and destroys it.
    pub fn pipeline(&self, dev: &impl PassDevice, d: &PipelineDescFfi, label: &str) -> Outcome<PipelineId> {
        dev.pipeline(&PipelineDescFfi { vs: self.vs, fs: self.fs, ..*d }, label)
    }

    /// Binds `pipe` and set 0 as [`Self::draw`] does, for a draw inside a render pass the pass opened itself (or
    /// one the shim opens around the bytes). Answers the sets bound (1).
    pub fn bind(&self, e: &mut Encoder, pipe: PipelineId, block: Option<BufferBinding>, t: &Inputs<'_>) -> Result<i32, Skip> {
        if self.engine && t.engine.is_none() {
            return Err(Skip::NoEngine);
        }
        e.set_pipeline(pipe);
        self.bind_set(e, block, t);
        Ok(1)
    }

    /// Set 0 as the plan made at load binds it: `block`, the engine and impulse blocks the program reads, its other
    /// blocks, the sampled images of `t` and the storage it declares.
    fn bind_set(&self, e: &mut Encoder, block: Option<BufferBinding>, t: &Inputs<'_>) {
        let mut ubo = [BufferBinding::default(); UNIFORM_SLOTS as usize];
        let mut nu = 0;
        for b in [block, if self.engine { t.engine } else { None }, if self.impulses { t.impulses } else { None }]
            .into_iter()
            .flatten()
        {
            ubo[nu] = b;
            nu += 1;
        }
        for &slot in &self.blocks {
            let zero = (!t.zero_ubo.is_null()).then_some(BufferBinding { slot, buffer: t.zero_ubo, offset: 0, bytes: 0 });
            if let Some(b) = t.blocks.iter().find(|b| b.slot == slot).copied().or(zero) {
                ubo[nu] = b;
                nu += 1;
            }
        }
        let mut img = [ImageBinding::default(); SAMPLED_SLOTS as usize];
        let n = self.sampled_into(t, &mut img);
        let mut sti = [ImageBinding::default(); IMAGE_SLOTS as usize];
        let mut ns = 0;
        for &b in &self.storage_images {
            if let Some(w) = t.storage_images.iter().find(|w| w.slot == b) {
                sti[ns] = *w;
                ns += 1;
            }
        }
        let sto = t.storage.as_slice();
        e.bind_set(0, &Bindings { uniforms: &ubo[..nu], storage: sto, sampled: &img[..n], storage_images: &sti[..ns] });
    }

    /// The sampled bindings into \`img\`: the image a binding owns, else its role's, else the stand-in.
    fn sampled_into(&self, t: &Inputs<'_>, img: &mut [ImageBinding]) -> usize {
        let mut n = 0;
        for s in &self.sampled {
            if n == img.len() {
                break;
            }
            if let Some(own) = t.own.iter().find(|o| o.slot == s.binding) {
                img[n] = *own;
                n += 1;
                continue;
            }
            let (mut image, mut sampler) = t.roles.get(s.role as usize).copied().unwrap_or((ImageId::NULL, t.fallback));
            if image.is_null() {
                image = t.stand_in[usize::from(s.dim3)];
                sampler = t.fallback;
            }
            img[n] = ImageBinding { slot: s.binding, image, sampler, mip: 0 };
            n += 1;
        }
        n
    }
}

/// A pass's tail of the push block, at \`GLSL_PUSH_TAIL_AT\`, before the draw it serves.
pub fn push_tail<T: Pod>(e: &mut Encoder, tail: &T) {
    e.push_constants(GLSL_PUSH_TAIL_AT, bytemuck::bytes_of(tail));
}

/// One program's block being filled (inside [\`Reflected::fill\`]): every write lands at its member's offset, an
/// array element at the member's stride, and nothing outside the member or the block.
pub struct Block<'a> {
    bytes: &'a mut [u8],
    stats: &'a mut Stats,
    names: &'a str,
    members: &'a [Member],
    label: &'a str,
    shim: bool,
}

impl Block<'_> {
    pub fn f32(&mut self, l: Loc, v: f32) {
        self.floats(l, &[v], 1);
    }
    pub fn vec2(&mut self, l: Loc, v: [f32; 2]) {
        self.floats(l, &v, 2);
    }
    pub fn vec3(&mut self, l: Loc, v: [f32; 3]) {
        self.floats(l, &v, 3);
    }
    pub fn vec4(&mut self, l: Loc, v: [f32; 4]) {
        self.floats(l, &v, 4);
    }
    /// A matrix, its sixteen lanes column by column.
    pub fn mat4(&mut self, l: Loc, v: &[f32; 16]) {
        self.floats(l, v, 16);
    }
    pub fn i32(&mut self, l: Loc, v: i32) {
        self.ints(l, &[v], 1);
    }
    pub fn ivec2(&mut self, l: Loc, v: [i32; 2]) {
        self.ints(l, &v, 2);
    }
    pub fn ivec3(&mut self, l: Loc, v: [i32; 3]) {
        self.ints(l, &v, 3);
    }
    pub fn ivec4(&mut self, l: Loc, v: [i32; 4]) {
        self.ints(l, &v, 4);
    }
    /// One float per ELEMENT of an array member, each at the member's stride (16 bytes under std140).
    pub fn each_f32(&mut self, l: Loc, v: &[f32]) {
        self.floats(l, v, 1);
    }
    pub fn each_i32(&mut self, l: Loc, v: &[i32]) {
        self.ints(l, v, 1);
    }
    pub fn each_vec4(&mut self, l: Loc, v: &[[f32; 4]]) {
        self.floats(l, bytemuck::cast_slice(v), 4);
    }

    /// Where element \`elem\` of \`lanes\` words lands; \`None\` (counted when \`l\` names a member) past it.
    fn at(&mut self, l: Loc, elem: usize, lanes: usize) -> Option<usize> {
        if !l.found() {
            return None;
        }
        let off = loose_member_span(l.desc, elem as i32, (lanes * 4) as i32, self.bytes.len() as i32);
        if off < 0 {
            self.stats.dropped += 1;
            return None;
        }
        Some(off as usize)
    }

    fn floats(&mut self, l: Loc, src: &[f32], lanes: usize) {
        for (e, one) in src.chunks_exact(lanes).enumerate() {
            let Some(off) = self.at(l, e, lanes) else { return };
            let dst = &mut self.bytes[off..off + lanes * 4];
            if l.desc.ints == 0 {
                dst.copy_from_slice(bytemuck::cast_slice(one));
                continue;
            }
            for (k, v) in one.iter().enumerate() {
                dst[k * 4..k * 4 + 4].copy_from_slice(&(*v as i32).to_le_bytes());
            }
            self.mismatch(l, "a float");
        }
    }

    fn ints(&mut self, l: Loc, src: &[i32], lanes: usize) {
        for (e, one) in src.chunks_exact(lanes).enumerate() {
            let Some(off) = self.at(l, e, lanes) else { return };
            let dst = &mut self.bytes[off..off + lanes * 4];
            if l.desc.ints != 0 {
                dst.copy_from_slice(bytemuck::cast_slice(one));
                continue;
            }
            for (k, v) in one.iter().enumerate() {
                dst[k * 4..k * 4 + 4].copy_from_slice(&(*v as f32).to_le_bytes());
            }
            self.mismatch(l, "an int");
        }
    }

    fn mismatch(&mut self, l: Loc, kind: &str) {
        self.stats.mismatched += 1;
        if self.stats.said && !self.shim {
            return;
        }
        self.stats.said = true;
        let name = self.members.get(usize::from(l.member)).and_then(|m| text(self.names, m.name)).unwrap_or("?");
        // a shim's program shares its members' names with others, so a name is said once for all of them
        if self.shim && !mismatch_first_said(name) {
            return;
        }
        global_always(&format!(
            "program {}: {kind} was written into {name}, which the shader declares the other kind -- \
             converted, but the pass names the wrong writer and must be fixed",
            self.label
        ));
    }
}

/// The frame's uniform blocks of one pass: one upload buffer every draw's block is appended to, started over
/// once per frame.
pub struct UniformArena {
    buf: BufferId,
    used: i64,
    seq: u32,
    full_said: bool,
}

/// An arena's bytes (C# \`PostChainVk.UboBytes\`).
pub const ARENA_BYTES: i64 = 32 << 10;
/// Every block starts on this: the largest \`minUniformBufferOffsetAlignment\` Vulkan allows, so no device query.
pub const ARENA_ALIGN: i64 = 256;

impl UniformArena {
    pub const fn new() -> Self {
        Self { buf: BufferId(0), used: 0, seq: 0, full_said: false }
    }

    /// The buffer, made on first ask.
    pub fn ensure(&mut self, dev: &impl PassDevice, label: &str, last_try: bool) -> Result<(), Made> {
        if !self.buf.is_null() {
            return Ok(());
        }
        let d = BufferDescFfi {
            bytes: ARENA_BYTES,
            usage: BufferUse::UNIFORM.bits(),
            memory: MemoryKind::Upload as u8,
            ..BufferDescFfi::default()
        };
        self.buf = dev.buffer(&d, label, last_try).map_err(|r| Made::of(r, last_try))?;
        Ok(())
    }

    /// Frame \`seq\` begins: the first call with a new number starts the arena over.
    pub fn begin(&mut self, seq: u32) {
        if seq != self.seq {
            self.seq = seq;
            self.used = 0;
        }
    }

    /// Records \`bytes\` into the arena and answers their binding at \`slot\`; \`None\` (said once) when it is full or
    /// was never made.
    pub fn put(&mut self, e: &mut Encoder, slot: u32, bytes: &[u8]) -> Option<BufferBinding> {
        let at = (self.used + ARENA_ALIGN - 1) & !(ARENA_ALIGN - 1);
        let len = bytes.len() as i64;
        if self.buf.is_null() || at + len > ARENA_BYTES {
            if !self.full_said {
                self.full_said = true;
                global_always("reflected programs: a pass's uniform arena is FULL this frame -- its later draws sit out");
            }
            return None;
        }
        e.update_buffer(self.buf, at, bytes);
        self.used = at + len;
        Some(BufferBinding { slot, buffer: self.buf, offset: at, bytes: len })
    }

    pub fn destroy(&mut self, dev: &impl PassDevice) {
        dev.drop_buffer(self.buf);
        *self = Self::new();
    }
}

impl Default for UniformArena {
    fn default() -> Self {
        Self::new()
    }
}

/// One reflected program slot of a pass.
#[derive(Default)]
pub enum Slot {
    /// Not loaded: a record that needs it answers \`NEED_PROGRAMS\` with the slot's bit.
    #[default]
    Wanted,
    /// Every text the shim had was refused; the pass runs without the stage. A later load still tries.
    Refused,
    Ready(Reflected),
}

impl Slot {
    /// Loads (replacing what was there): 0, or the refusal code. A refusal that is not \`last\` leaves the slot
    /// wanted, so the shim's next text (the embedded one after an override) is asked for; the last is said.
    pub fn load(
        &mut self,
        dev: &impl PassDevice,
        src: &Source<'_>,
        role_of: impl Fn(&str) -> u8,
        last: bool,
    ) -> u8 {
        self.drop_on(dev);
        match Reflected::load(dev, src, role_of) {
            Ok(r) => {
                *self = Slot::Ready(r);
                0
            }
            Err(r) => {
                if last {
                    *self = Slot::Refused;
                    global_always(&format!("reflected program {}: REFUSED (logged above) -- its stage sits out", src.label));
                }
                r.code()
            }
        }
    }

    pub fn get(&mut self) -> Option<&mut Reflected> {
        match self {
            Slot::Ready(r) => Some(r),
            _ => None,
        }
    }

    pub fn is_wanted(&self) -> bool {
        matches!(self, Slot::Wanted)
    }

    /// Destroys the program and wants it again (a shader reload).
    pub fn drop_on(&mut self, dev: &impl PassDevice) {
        if let Slot::Ready(r) = self {
            r.destroy(dev);
        }
        *self = Slot::Wanted;
    }
}

#[cfg(test)]
pub(crate) mod tests;
