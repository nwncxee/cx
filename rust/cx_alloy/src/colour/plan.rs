//! The bind plan: what each set-0 declaration of a colour program binds, resolved once per program, and the
//! bind set a draw gets from it and the frame's resources.
//!
//! The plan is built once per program from what it declares ([`super::declared`]). A record resolves each entry against:
//! - the item's own bindings ([`Own`]): what only the caller knows for this draw (a hosted stage's images, a
//!   lightmap page by name, a pass's own storage);
//! - the textures it goes by the engine's names for ([`Names`]): its diffuse and its engine units, looked up in the
//!   texture table ([`owned_textures`]) as the set is made;
//! - the frame's resources by kind ([`FrameBinds`]), which the shim fills once per pass call;
//! - the stand-in of the declaration's type, which reads as zero.

use bytemuck::{Pod, Zeroable};
use cx_host::services::alloy::owned_textures::{owned_stand_in_get, vk_bound};
use cx_vk::execute::encode::Bindings;
use cx_vk::pipeline::layout::{IMAGE_SLOTS, SAMPLED_SLOTS, STORAGE_SLOTS, UNIFORM_SLOTS};
use cx_vk::types::{BufferBinding, ImageBinding, ImageId, SamplerId};

/// What a [`PlanEntry`] declares (C# `VkBindKind`, by set-0 class).
pub mod class {
    pub const UBO: u8 = 0;
    pub const SSBO: u8 = 1;
    pub const STORAGE_IMAGE: u8 = 2;
    pub const SAMPLED: u8 = 3;
}

/// A uniform block's kind (C# `VkUboKind`, same order).
pub mod ubo {
    pub const ZERO: u8 = 0;
    /// The program's loose block, staged per draw into the arena.
    pub const LOOSE: u8 = 1;
    pub const PASS: u8 = 2;
    pub const ENGINE: u8 = 3;
    pub const PROBE_SH: u8 = 4;
    pub const IMPULSES: u8 = 5;
    pub const FLUID: u8 = 6;
    /// The sky engine's `CxSky` block (point 7), packed once a frame.
    pub const SKY: u8 = 7;
    pub const KINDS: usize = 8;
}

/// A storage block's kind (C# `VkSsboKind`, same order).
pub mod ssbo {
    pub const ZERO: u8 = 0;
    pub const LIGHTS: u8 = 1;
    pub const CLUSTER_COUNT: u8 = 2;
    pub const CLUSTER_IDX: u8 = 3;
    pub const MOVERS: u8 = 4;
    pub const CONTENT: u8 = 5;
    pub const DRAW: u8 = 6;
    pub const DRAW_IDX: u8 = 7;
    pub const BONES: u8 = 8;
    pub const TEX_H: u8 = 9;
    pub const PLT: u8 = 10;
    pub const CHART: u8 = 11;
    pub const KINDS: usize = 12;
}

/// A sampler declaration's kind (C# `VkSampledKind`, same order). The frame kinds come from
/// [`super::FrameBinds::sampled`]; [`sampled::TEX_UNIT`] and [`sampled::DIFFUSE`] are the draw's ([`super::Names`]), and
/// [`sampled::CUSTOM_NAME`] only the item's own bindings carry.
pub mod sampled {
    pub const STAND_IN: u8 = 0;
    pub const TEX_UNIT: u8 = 1;
    pub const TEX_UNIT_NOISE: u8 = 2;
    pub const DIFFUSE: u8 = 3;
    pub const PLT_PAL: u8 = 4;
    pub const PROBE: u8 = 5;
    pub const SUN_SHADOW: u8 = 6;
    pub const SUN_DYN_SHADOW: u8 = 7;
    pub const LOCAL_SHADOW: u8 = 8;
    pub const LOCAL_DYN_SHADOW: u8 = 9;
    /// The deferred walk's surface record: bound only to the draws that inherit it, which the shim says per bind.
    pub const LIGHT_REC: u8 = 10;
    pub const LIGHT_VOL: u8 = 11;
    pub const SSAO: u8 = 12;
    pub const SCENE_DEPTH: u8 = 13;
    pub const VFOG_VOL: u8 = 14;
    pub const SKY_MAP: u8 = 15;
    pub const OIT_DEPTH_OR_COVER_ESM: u8 = 16;
    pub const WATER_FB_COLOR: u8 = 17;
    pub const WATER_FB_DEPTH: u8 = 18;
    pub const WATER_NOISE: u8 = 19;
    pub const WATER_ENV_MAP: u8 = 20;
    pub const FLUID_SIM: u8 = 21;
    pub const FLUID_OCEAN_C0: u8 = 22;
    pub const FLUID_OCEAN_C0N: u8 = 23;
    pub const FLUID_OCEAN_C1: u8 = 24;
    pub const FLUID_ENV: u8 = 25;
    pub const FLUID_OBSTACLE: u8 = 26;
    pub const FLUID_HULL: u8 = 27;
    pub const FLUID_FLOW_MAP: u8 = 28;
    pub const FLUID_FLOW_FIELD: u8 = 29;
    pub const FLUID_VEL: u8 = 30;
    pub const FLUID_GROUND_WET: u8 = 31;
    pub const FLUID_WATER_DEP: u8 = 32;
    pub const WX_STAND: u8 = 33;
    /// The last kind: `KINDS` follows it, and the shim's self-check holds its enum to the same count.
    pub const CUSTOM_NAME: u8 = 34;
    pub const KINDS: usize = CUSTOM_NAME as usize + 1;

    /// Read through the comparison sampler when the declaration's type is a `*Shadow` one, else raw.
    pub const fn shadowed(kind: u8) -> bool {
        matches!(kind, SUN_SHADOW..=LOCAL_DYN_SHADOW)
    }

    /// Only the draw knows what it binds.
    pub const fn per_draw(kind: u8) -> bool {
        matches!(kind, TEX_UNIT | DIFFUSE | CUSTOM_NAME)
    }
}

/// A sampler declaration's stand-in (C# `VkStandInKind`, same order).
pub mod stand_in {
    pub const TEX_2D: u8 = 0;
    pub const TEX_U2D: u8 = 1;
    pub const TEX_2D_ARRAY: u8 = 2;
    pub const DEPTH_2D_ARRAY_SHADOW: u8 = 3;
    pub const TEX_CUBE: u8 = 4;
    pub const DEPTH_CUBE_ARRAY: u8 = 5;
    pub const DEPTH_CUBE_ARRAY_SHADOW: u8 = 6;
    pub const TEX_3D: u8 = 7;
    pub const KINDS: usize = 8;
}

/// [`PlanEntry::flags`]: the declaration's type ends in `Shadow`.
pub const FLAG_SHADOW: u8 = 1;

/// The decal layer's images, a storage-image declaration's kind (C# `DecalImage`, same order): any other name takes
/// the albedo layer.
pub mod decal {
    pub const ALBEDO: u8 = 0;
    pub const DEPTHS: u8 = 1;
    pub const NORMAL: u8 = 2;
    pub const MATERIAL: u8 = 3;
    pub const KINDS: usize = 4;
}

/// One set-0 declaration, resolved (C# mirror `RustAlloyPlanEntry`, 12 bytes): its binding, [`class`], kind within the
/// class; for a sampler the [`stand_in`] of its type, [`FLAG_SHADOW`] and the engine unit of a [`sampled::TEX_UNIT`]; and
/// which of the program's declarations it is, for its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct PlanEntry {
    pub binding: u32,
    pub class: u8,
    pub kind: u8,
    pub stand_in: u8,
    pub flags: u8,
    pub unit: u16,
    pub decl: u16,
}

/// Can [`resolve`] bind every entry: known classes and kinds, and no more of a class than the set has slots.
pub fn usable(plan: &[PlanEntry]) -> bool {
    let mut n = [0u32; 4];
    for e in plan {
        let ok = match e.class {
            class::UBO => (e.kind as usize) < ubo::KINDS,
            class::SSBO => (e.kind as usize) < ssbo::KINDS,
            class::STORAGE_IMAGE => (e.kind as usize) < decal::KINDS,
            class::SAMPLED => (e.kind as usize) < sampled::KINDS && (e.stand_in as usize) < stand_in::KINDS,
            _ => false,
        };
        if !ok {
            return false;
        }
        n[e.class as usize] += 1;
    }
    n[0] <= UNIFORM_SLOTS && n[1] <= STORAGE_SLOTS && n[2] <= IMAGE_SLOTS && n[3] <= SAMPLED_SLOTS
}

/// The frame's resources by kind (C# mirror `RustAlloyFrameBinds`, 1192 bytes), filled by the shim once per pass
/// call with the kinds the call's programs read. Slots are ignored: each entry is placed on the declaration's.
/// - `ubo[ZERO]` is the zero uniform buffer and `ssbo[ZERO]` the zero storage buffer, every fallback's;
/// - `ubo[PASS]` / `ubo[ENGINE]`: the staged block in the arena, or a null buffer when it could not be staged,
///   which a program that reads it cannot draw without ([`Missing`]);
/// - another null buffer falls back to the zero one, as the C# bind does;
/// - `sampled[k]` a null image: not live this frame, so the stand-in. The four shadow kinds carry the raw sampler;
///   a `*Shadow` declaration takes [`Self::shadow`] instead;
/// - `decal`: the storage images a decal-reading program binds, by [`decal`].
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
#[repr(C)]
pub struct FrameBinds {
    pub ubo: [BufferBinding; ubo::KINDS],
    pub ssbo: [BufferBinding; ssbo::KINDS],
    pub sampled: [ImageBinding; sampled::KINDS],
    pub stand_in: [ImageBinding; stand_in::KINDS],
    pub decal: [ImageId; decal::KINDS],
    pub shadow: SamplerId,
    pub _pad: u32,
}

impl Default for FrameBinds {
    fn default() -> Self {
        Zeroable::zeroed()
    }
}

/// What a draw binds that only it knows, by binding and by texture name: these win over the frame's and the stand-ins.
#[derive(Clone, Copy, Debug, Default)]
pub struct Own<'a> {
    pub sampled: &'a [ImageBinding],
    pub images: &'a [ImageBinding],
    pub storage: &'a [BufferBinding],
    pub uniforms: &'a [BufferBinding],
    /// `None` leaves a diffuse or an engine unit its stand-in.
    pub names: Option<Names<'a>>,
}

/// The engine's names of a draw's textures.
#[derive(Clone, Copy, Debug)]
pub struct Names<'a> {
    /// The diffuse, then engine unit 1, 2, ...; 0 (or past the end) is none.
    pub units: &'a [i32],
    /// [`crate::device::PassDevice::frame`], what a texture looked up is marked drawn in.
    pub frame: i64,
}

impl Names<'_> {
    /// Texture `gl` for `slot`, or `None` when it has no image to read now. Asking marks it drawn, and wanted when it is
    /// parked: a texture nothing asks for is what gets evicted, and one nothing wants stays away.
    fn image(&self, slot: u32, gl: u32) -> Option<ImageBinding> {
        let (image, sampler) = if gl == 0 { (0, 0) } else { vk_bound(gl, self.frame) };
        (image != 0).then_some(ImageBinding { slot, image: ImageId(image), sampler: SamplerId(sampler), mip: 0 })
    }

    /// Sampled entry `e` when it goes by a name of the draw's: its diffuse, or an engine unit -- the black map's where the
    /// draw has none there. `None` for one to be bound as the frame has it.
    pub fn bound(&self, e: &PlanEntry) -> Option<ImageBinding> {
        let unit = |n: u16| self.units.get(usize::from(n)).map_or(0, |&gl| gl as u32);
        match e.kind {
            sampled::DIFFUSE => self.image(e.binding, unit(0)),
            sampled::TEX_UNIT => self.image(e.binding, unit(e.unit)).or_else(|| self.image(e.binding, owned_stand_in_get().1)),
            _ => None,
        }
    }
}

/// What sampled entry `e` of a draw's plan binds that is the draw's own: its caller's image for the slot, else its
/// texture by name.
pub fn own_sampled(e: &PlanEntry, own: &Own<'_>) -> Option<ImageBinding> {
    by_slot(own.sampled, e.binding, |b| b.slot).or_else(|| own.names.as_ref()?.bound(e))
}

/// A block the program reads that the frame could not stage: the draw sits out, as the C# sky's did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Pass,
    Engine,
}

/// The blocks a draw of `plan` needs the frame to have staged ([`resolve`]'s only failure), checked without
/// building the set.
pub fn check(plan: &[PlanEntry], t: &FrameBinds) -> Result<(), Missing> {
    for e in plan {
        if e.class == class::UBO && matches!(e.kind, ubo::PASS | ubo::ENGINE) && t.ubo[e.kind as usize].buffer.is_null() {
            return Err(if e.kind == ubo::PASS { Missing::Pass } else { Missing::Engine });
        }
    }
    Ok(())
}

/// One bind set, on the stack: the arrays [`resolve`] fills.
#[derive(Clone, Copy, Debug)]
pub struct SetScratch {
    ubo: [BufferBinding; UNIFORM_SLOTS as usize],
    ssbo: [BufferBinding; STORAGE_SLOTS as usize],
    sampled: [ImageBinding; SAMPLED_SLOTS as usize],
    images: [ImageBinding; IMAGE_SLOTS as usize],
    n: [usize; 4],
}

impl Default for SetScratch {
    fn default() -> Self {
        Self {
            ubo: [BufferBinding::default(); UNIFORM_SLOTS as usize],
            ssbo: [BufferBinding::default(); STORAGE_SLOTS as usize],
            sampled: [ImageBinding::default(); SAMPLED_SLOTS as usize],
            images: [ImageBinding::default(); IMAGE_SLOTS as usize],
            n: [0; 4],
        }
    }
}

impl SetScratch {
    pub(crate) fn clear(&mut self) {
        self.n = [0; 4];
    }

    pub(crate) fn uniform(&mut self, b: BufferBinding) {
        self.ubo[self.n[0]] = b;
        self.n[0] += 1;
    }

    pub(crate) fn storage(&mut self, b: BufferBinding) {
        self.ssbo[self.n[1]] = b;
        self.n[1] += 1;
    }

    pub(crate) fn image(&mut self, b: ImageBinding) {
        self.images[self.n[2]] = b;
        self.n[2] += 1;
    }

    pub(crate) fn sampled(&mut self, b: ImageBinding) {
        self.sampled[self.n[3]] = b;
        self.n[3] += 1;
    }

    /// The set as the encoder takes it.
    pub fn bindings(&self) -> Bindings<'_> {
        Bindings {
            uniforms: &self.ubo[..self.n[0]],
            storage: &self.ssbo[..self.n[1]],
            sampled: &self.sampled[..self.n[3]],
            storage_images: &self.images[..self.n[2]],
        }
    }
}

fn by_slot<T: Copy>(own: &[T], slot: u32, of: impl Fn(&T) -> u32) -> Option<T> {
    own.iter().find(|b| of(b) == slot).copied()
}

fn on(slot: u32, b: BufferBinding) -> BufferBinding {
    BufferBinding { slot, ..b }
}

/// The bind set of `plan` (checked [`usable`] when the program was registered) for one draw: `loose` is the
/// program's block staged in the arena (`None`: the zero buffer, as the C# bind gives an unstaged one).
pub fn resolve(
    plan: &[PlanEntry],
    t: &FrameBinds,
    loose: Option<BufferBinding>,
    own: &Own<'_>,
    out: &mut SetScratch,
) -> Result<(), Missing> {
    out.clear();
    let zero_ubo = |slot| BufferBinding { slot, buffer: t.ubo[ubo::ZERO as usize].buffer, offset: 0, bytes: 0 };
    let zero_ssbo = |slot| BufferBinding { slot, buffer: t.ssbo[ssbo::ZERO as usize].buffer, offset: 0, bytes: 0 };
    for e in plan {
        let slot = e.binding;
        match e.class {
            class::UBO => {
                if let Some(b) = by_slot(own.uniforms, slot, |b| b.slot) {
                    out.uniform(b);
                    continue;
                }
                let b = match e.kind {
                    ubo::LOOSE => loose.map_or(zero_ubo(slot), |l| on(slot, l)),
                    ubo::PASS | ubo::ENGINE => {
                        let b = t.ubo[e.kind as usize];
                        if b.buffer.is_null() {
                            return Err(if e.kind == ubo::PASS { Missing::Pass } else { Missing::Engine });
                        }
                        on(slot, b)
                    }
                    ubo::PROBE_SH | ubo::IMPULSES | ubo::FLUID | ubo::SKY => {
                        let b = t.ubo[e.kind as usize];
                        if b.buffer.is_null() { zero_ubo(slot) } else { on(slot, b) }
                    }
                    _ => zero_ubo(slot),
                };
                out.uniform(b);
            }
            class::SSBO => {
                let b = by_slot(own.storage, slot, |b| b.slot).unwrap_or_else(|| {
                    let b = t.ssbo[e.kind as usize];
                    if e.kind == ssbo::ZERO || b.buffer.is_null() { zero_ssbo(slot) } else { on(slot, b) }
                });
                out.storage(b);
            }
            class::STORAGE_IMAGE => {
                let b = by_slot(own.images, slot, |b| b.slot).unwrap_or(ImageBinding {
                    slot,
                    image: t.decal[e.kind as usize],
                    ..ImageBinding::default()
                });
                out.image(b);
            }
            _ => {
                let b = own_sampled(e, own).unwrap_or_else(|| sampled_of(e, t));
                out.sampled(b);
            }
        }
    }
    Ok(())
}

/// A sampler declaration that is not the draw's own: the frame's image of its kind, else the stand-in of its type.
pub(crate) fn sampled_of(e: &PlanEntry, t: &FrameBinds) -> ImageBinding {
    let slot = e.binding;
    if e.kind != sampled::STAND_IN && !sampled::per_draw(e.kind) {
        let mut b = t.sampled[e.kind as usize];
        if !b.image.is_null() {
            if e.flags & FLAG_SHADOW != 0 && sampled::shadowed(e.kind) {
                b.sampler = t.shadow;
            }
            return ImageBinding { slot, ..b };
        }
    }
    ImageBinding { slot, ..t.stand_in[e.stand_in as usize] }
}
