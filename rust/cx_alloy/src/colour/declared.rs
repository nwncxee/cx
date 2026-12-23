//! A program's bind plan out of what it declares: each set-0 declaration's class, its kind within it (a block's by the slot
//! it sits on, an image's by its name) and, for a sampler, the stand-in of its type. Built once per program, by whoever
//! registers it ([`super::program::register`]) and whoever hands its declarations to the shim, whose own binds
//! read the same entries.
//!
//! **Tolerance.** A program an author overrode may declare anything: a slot no kind has is the zero buffer, a sampler no
//! kind names is a [`sampled::CUSTOM_NAME`] its draw may answer by name, a second sampler on a binding already listed is
//! passed over (the first wins), and what is past the set's slots of a class is left out.

use alloc::vec::Vec;

use bytemuck::{Pod, Zeroable};
use cx_core::graphics::vk::glsl::{
    BIND_SAMPLED, BIND_STORAGE_BLOCK, BIND_STORAGE_IMAGE, BIND_UNIFORM_BLOCK, GLSL_LOOSE_BINDING, GlslOpaqueOut,
};
use cx_vk::pipeline::layout::{IMAGE_SLOTS, SAMPLED_SLOTS, STORAGE_SLOTS, UNIFORM_SLOTS};

use super::plan::{FLAG_SHADOW, PlanEntry, class, decal, sampled, ssbo, stand_in, ubo};

/// A uniform block's kind by its slot (C# `UboSlots`).
fn ubo_at(binding: u32) -> u8 {
    match binding {
        0 => ubo::PASS,
        1 => ubo::PROBE_SH,
        2 => ubo::ENGINE,
        GLSL_LOOSE_BINDING => ubo::LOOSE,
        5 => ubo::IMPULSES,
        6 => ubo::FLUID,
        7 => ubo::SKY,
        _ => ubo::ZERO,
    }
}

/// A storage block's kind by its slot (C# `SsboSlots`).
fn ssbo_at(binding: u32) -> u8 {
    match binding {
        0 => ssbo::DRAW,
        1 => ssbo::DRAW_IDX,
        2 => ssbo::BONES,
        3 => ssbo::TEX_H,
        7 => ssbo::PLT,
        8 => ssbo::LIGHTS,
        9 => ssbo::CLUSTER_COUNT,
        10 => ssbo::CLUSTER_IDX,
        11 => ssbo::MOVERS,
        13 => ssbo::CHART,
        15 => ssbo::CONTENT,
        _ => ssbo::ZERO,
    }
}

fn decal_named(name: &str) -> u8 {
    match name {
        "uDecalSurf" => decal::DEPTHS,
        "uDecalNrm" => decal::NORMAL,
        "uDecalPbr" => decal::MATERIAL,
        _ => decal::ALBEDO,
    }
}

fn stand_in_of(ty: &str) -> u8 {
    match ty {
        "usampler2D" => stand_in::TEX_U2D,
        "sampler2DArray" => stand_in::TEX_2D_ARRAY,
        "sampler2DArrayShadow" => stand_in::DEPTH_2D_ARRAY_SHADOW,
        "samplerCube" => stand_in::TEX_CUBE,
        "samplerCubeArray" => stand_in::DEPTH_CUBE_ARRAY,
        "samplerCubeArrayShadow" => stand_in::DEPTH_CUBE_ARRAY_SHADOW,
        "sampler3D" => stand_in::TEX_3D,
        _ => stand_in::TEX_2D,
    }
}

/// A sampler's kind by its name, and the engine unit of a `texUnit`*n*.
fn sampled_named(name: &str) -> (u8, u16) {
    if let Some(n) = name.strip_prefix("texUnit").filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        && let Ok(n) = n.parse::<i32>()
    {
        // unit 0 is the diffuse, which is bound by another name; one past the engine's units is never bound
        return if n >= 1 { (sampled::TEX_UNIT, u16::try_from(n).unwrap_or(u16::MAX)) } else { (sampled::STAND_IN, 0) };
    }
    let kind = match name {
        "texUnitNoise" => sampled::TEX_UNIT_NOISE,
        "uTex" => sampled::DIFFUSE,
        "uPltPal" => sampled::PLT_PAL,
        "uProbe" => sampled::PROBE,
        "uSunShadow" | "uSunShadowRaw" | "uCover" => sampled::SUN_SHADOW,
        "uSunDynShadow" | "uSunDynShadowRaw" => sampled::SUN_DYN_SHADOW,
        "uLocalShadow" | "uLocalShadowRaw" => sampled::LOCAL_SHADOW,
        "uLocalDynShadow" | "uLocalDynShadowRaw" => sampled::LOCAL_DYN_SHADOW,
        "uLightRec" => sampled::LIGHT_REC,
        "uLightVol" => sampled::LIGHT_VOL,
        "uSsao" => sampled::SSAO,
        "uSceneDepth" => sampled::SCENE_DEPTH,
        "uVFogVol" => sampled::VFOG_VOL,
        "uSkyMap" => sampled::SKY_MAP,
        "uOitDepth" | "uCoverEsm" => sampled::OIT_DEPTH_OR_COVER_ESM,
        "uFbColor" => sampled::WATER_FB_COLOR,
        "uFbDepth" => sampled::WATER_FB_DEPTH,
        "uNoise" => sampled::WATER_NOISE,
        "uEnvMap" => sampled::WATER_ENV_MAP,
        "uFlSim" => sampled::FLUID_SIM,
        "uFlOceanC0" => sampled::FLUID_OCEAN_C0,
        "uFlOceanC0N" => sampled::FLUID_OCEAN_C0N,
        "uFlOceanC1" => sampled::FLUID_OCEAN_C1,
        "uFlEnvMap" => sampled::FLUID_ENV,
        "uFlObstacle" => sampled::FLUID_OBSTACLE,
        "uFlHull" => sampled::FLUID_HULL,
        "uFlFlowMap" => sampled::FLUID_FLOW_MAP,
        "uFlFlowField" => sampled::FLUID_FLOW_FIELD,
        "uFlVel" => sampled::FLUID_VEL,
        "uFlGroundWet" => sampled::FLUID_GROUND_WET,
        "uFlWaterDep" => sampled::FLUID_WATER_DEP,
        "uWxStand" => sampled::WX_STAND,
        _ => sampled::CUSTOM_NAME,
    };
    (kind, 0)
}

/// Entry `decl` of a class, as it is resolved.
fn entry(class: u8, decl: usize, o: &GlslOpaqueOut) -> PlanEntry {
    let e = PlanEntry { binding: o.binding, class, decl: decl as u16, ..PlanEntry::default() };
    match class {
        class::UBO => PlanEntry { kind: ubo_at(o.binding), ..e },
        class::SSBO => PlanEntry { kind: ssbo_at(o.binding), ..e },
        class::STORAGE_IMAGE => PlanEntry { kind: decal_named(&o.name), ..e },
        _ => {
            let (kind, unit) = sampled_named(&o.name);
            let flags = if o.ty.ends_with("Shadow") { FLAG_SHADOW } else { 0 };
            PlanEntry { kind, unit, stand_in: stand_in_of(&o.ty), flags, ..e }
        }
    }
}

/// The plan of `declared`, class by class (uniform, storage, storage image, sampled), each in the order declared.
pub fn build(declared: &[GlslOpaqueOut]) -> Vec<PlanEntry> {
    const CLASSES: [(u8, u8, u32); 4] = [
        (BIND_UNIFORM_BLOCK, class::UBO, UNIFORM_SLOTS),
        (BIND_STORAGE_BLOCK, class::SSBO, STORAGE_SLOTS),
        (BIND_STORAGE_IMAGE, class::STORAGE_IMAGE, IMAGE_SLOTS),
        (BIND_SAMPLED, class::SAMPLED, SAMPLED_SLOTS),
    ];
    let mut plan: Vec<PlanEntry> = Vec::with_capacity(declared.len());
    for (kind, class, slots) in CLASSES {
        let first = plan.len();
        for (decl, o) in declared.iter().enumerate().take(usize::from(u16::MAX)) {
            if o.set != 0 || o.kind != kind || plan.len() - first >= slots as usize {
                continue;
            }
            if class == class::SAMPLED && plan[first..].iter().any(|e| e.binding == o.binding) {
                continue;
            }
            plan.push(entry(class, decl, o));
        }
    }
    plan
}

/// The kinds a plan reads, a bit each (C# mirror `RustAlloyReads`, 24 bytes): what a call's programs need of the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(C)]
pub struct Reads {
    pub sampled: u64,
    pub ubo: u32,
    pub ssbo: u32,
    /// 1 when it reads a storage image.
    pub images: u32,
    pub _pad: u32,
}

impl Reads {
    pub fn of(plan: &[PlanEntry]) -> Self {
        let mut r = Self::default();
        for e in plan {
            match e.class {
                class::UBO => r.ubo |= 1 << e.kind,
                class::SSBO => r.ssbo |= 1 << e.kind,
                class::STORAGE_IMAGE => r.images = 1,
                _ => r.sampled |= 1 << e.kind,
            }
        }
        r
    }
}

/// Appends what a program's holder is handed of its plan: [`Reads`], the count, the entries.
pub fn pack(declared: &[GlslOpaqueOut], out: &mut Vec<u8>) {
    let plan = build(declared);
    out.extend_from_slice(bytemuck::bytes_of(&Reads::of(&plan)));
    out.extend_from_slice(&(plan.len() as u32).to_le_bytes());
    out.extend_from_slice(bytemuck::cast_slice(&plan));
}

#[cfg(test)]
mod tests;
