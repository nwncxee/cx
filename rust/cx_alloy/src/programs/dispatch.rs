//! Which dispatch each pass's compute slot holds, and loading it: the override, then the shipped stage, each resolved
//! ([`cx_core::alloy::shader::dispatch`]), built and offered to the pass in turn until it takes one ([`climb`]).
//!
//! **Thread:** the game's, but for [`text`]. **Locks:** as [`super::slots`].

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use cx_core::alloy::pass::{deferred, hdr_space, probe, ssr};
use cx_core::alloy::shader::Log;
use cx_core::alloy::shader::authored::{self, Kind};
use cx_core::alloy::shader::dispatch::{
    self, AIR_DIV, At, Dispatch, From, Made, Plain, REC_CAP_DEFINE, Resolved, Text, WAVE, Who,
};
use cx_core::alloy::shader::program::DeviceOpts;
use cx_core::graphics::vk::glsl::{GlslLooseOut, GlslProgramOut};
use cx_core::graphics::vk::glsl::types::{GLSL_LOOSE_BINDING, VK_UNIFORM_BASE};
use cx_core::graphics::vk::spirv::{MemberLayout, STORAGE_UNIFORM, reflect_block};
use cx_vk::error::Refusal;
use cx_vk::types::{PipelineId, ShaderKind};

use super::build::Compiler;
use super::slots;
use super::source::{self as chain, HostLog, with_chain, with_chain_if_here};
use crate::device::PassDevice;
use crate::{
    PASS_AIR, PASS_BLOOM, PASS_CASTER_GATHER, PASS_CULL, PASS_DEFERRED, PASS_FOG, PASS_HDR_SPACE, PASS_LIGHT_GRID,
    PASS_LIGHTMAP, PASS_MOTION, PASS_OIT, PASS_OWNED, PASS_PROBE, PASS_SKY_VIEW, PASS_SNOW_SHEET, PASS_SSAO, PASS_SSR,
    PASS_WEATHER, PASS_WX_SURFACE,
};
use crate::{
    air, bloom, caster_gather, cull, fog, light_grid, lightmap, motion, oit, sky_view, snow_sheet, ssao, status, weather,
};

/// The dispatch slot `slot` of `pass` holds; `None` for one that is not a slot of the kind loaded here.
pub fn find(pass: u8, slot: u32) -> Option<Dispatch> {
    const FULLSCREEN: &str = "cx_fullscreen_v";
    let at = u8::try_from(slot).ok()?;
    let plain = |who, label, plain| Dispatch::plain(who, label, "", plain);
    Some(match (pass, at) {
        (PASS_CULL, cull::SLOT_CULL) => Dispatch::plain(Who::Cull, "CullPassVk frustum cull", "cx_cull_c", Plain::File),
        (PASS_CULL, cull::SLOT_SORT) => {
            Dispatch::plain(Who::Cull, "CullPassVk back-to-front rank sort", "cx_cullsort_c", Plain::File)
        }
        (PASS_CULL, cull::SLOT_HIZ_FIRST) => {
            Dispatch::plain(Who::Cull, "CullPassVk hi-Z first level", "cx_hiz_c", Plain::Defined("CX_HIZ_FIRST"))
        }
        (PASS_CULL, cull::SLOT_HIZ) => Dispatch::plain(Who::Cull, "CullPassVk hi-Z level", "cx_hiz_c", Plain::File),
        (PASS_CASTER_GATHER, caster_gather::SLOT_VIEW) => {
            plain(Who::Gather, "CasterGatherVk caster cull", Plain::CasterCull { layers: false })
        }
        (PASS_CASTER_GATHER, caster_gather::SLOT_LAYER) => {
            plain(Who::Gather, "CasterGatherVk layered caster cull", Plain::CasterCull { layers: true })
        }
        (PASS_HDR_SPACE, hdr_space::SLOT_SPACE) => {
            Dispatch::plain(Who::Renderer, "vk hdr space bracket", "cx_hdrspace_cs", Plain::Sided("CX_HDRSPACE_GROUP"))
        }
        (PASS_BLOOM, bloom::SLOT_CHAIN) => {
            Dispatch { label: "bloom compute", file: "cx_bloom_cs", who: Who::Bloom, made: Made::Bloom }
        }
        (PASS_MOTION, motion::SLOT_CAMERA) => {
            Dispatch::pair(Who::Motion, "vk camera velocity", FULLSCREEN, "cx_motioncam_f", false)
        }
        (PASS_SSAO, ssao::SLOT_VISIBILITY) => {
            Dispatch::pair(Who::Ssao, "vk SSAO visibility", "cx_post_vs", "cx_ssao_fs", true)
        }
        (PASS_SSAO, ssao::SLOT_BLUR) => Dispatch::pair(Who::Ssao, "vk SSAO blur", "cx_post_vs", "cx_ssaoblur_fs", true),
        (PASS_SSAO, ssao::SLOT_ACCUMULATE) => {
            Dispatch::pair(Who::Ssao, "vk SSAO accumulate", FULLSCREEN, "cx_aoaccum_f", false)
        }
        (PASS_SSAO, ssao::SLOT_HALF_DEPTH) => plain(Who::Ssao, "vk ssao half depth", Plain::HalfDepth),
        (PASS_SSR, ssr::SLOT_HIZ) => Dispatch::chained("vk ssr hi-Z", SPD, Plain::HiZ, true),
        (PASS_SSR, ssr::SLOT_HIZ_HALF) => Dispatch::chained("vk ssr hi-Z half", SPD, Plain::HiZHalf, false),
        (PASS_SSR, ssr::SLOT_MIP) => Dispatch::chained("vk ssr colour chain", SPD, Plain::File, true),
        (PASS_SSR, ssr::SLOT_DRY) => plain(Who::Renderer, "vk ssr dry scan", Plain::DryScan),
        (PASS_DEFERRED, deferred::SLOT_SHADOW) => {
            Dispatch::defined("vk deferred shadow record", "cx_defshadow_cs", "", WAVE)
        }
        (PASS_DEFERRED, deferred::SLOT_WALK) => Dispatch::held("vk deferred walk", WALK),
        (PASS_DEFERRED, deferred::SLOT_FILM) => Dispatch::defined("vk deferred film", WALK, "CX_FILM_PASS 1", ""),
        (PASS_DEFERRED, deferred::SLOT_DEBT) => Dispatch::defined("vk mover debt", "cx_moverdebt", "", WAVE),
        (PASS_DEFERRED, deferred::SLOT_SUN) => Dispatch::held("vk deferred sun", "cx_defsun_cs"),
        (PASS_DEFERRED, deferred::SLOT_INLOOP) => {
            Dispatch::defined("vk deferred in-loop taps", WALK, "CX_SH_INLOOP 1", "")
        }
        (PASS_DEFERRED, deferred::SLOT_WAVE) => {
            Dispatch::defined("vk deferred walk with wave lockstep", WALK, WAVE, "")
        }
        (PASS_DEFERRED, deferred::SLOT_WAVE_FILM) => {
            Dispatch::defined("vk deferred film with wave lockstep", WALK, "CX_FILM_PASS 1\nCX_WALK_WAVE 1", "")
        }
        (PASS_DEFERRED, deferred::SLOT_KIND) => {
            Dispatch::defined("vk deferred walk for skin and strands", WALK, "CX_KIND_WALK 1", "")
        }
        (PASS_DEFERRED, deferred::SLOT_KIND_WAVE) => {
            let label = "vk deferred walk for skin and strands with wave lockstep";
            Dispatch::defined(label, WALK, "CX_KIND_WALK 1\nCX_WALK_WAVE 1", "")
        }
        (PASS_LIGHT_GRID, light_grid::SLOT_CLUSTER) => Dispatch::held("vk froxel build", "cx_cluster_cs"),
        (PASS_LIGHT_GRID, light_grid::SLOT_VOLUME) => Dispatch::held("vk light volume fill", "cx_lightvol_c"),
        (PASS_OIT, oit::SLOT_COMPOSITE) => {
            let sided = Plain::Sided("CX_OITRESOLVE_GROUP");
            Dispatch::plain(Who::Renderer, "vk oit resolve compute", "cx_oitresolve_cs", sided)
        }
        (PASS_OIT, oit::SLOT_FOLIAGE) => Dispatch::held("vk oit foliage light", "cx_oitfol_cs"),
        (PASS_OIT, oit::SLOT_FOLIAGE_WAVE) => {
            Dispatch::defined("vk oit foliage light (wave)", "cx_oitfol_cs", WAVE, "")
        }
        (PASS_LIGHTMAP, lightmap::SLOT_ENCODER) => {
            Dispatch::defined("vk lightmap encoder", "cx_bakeenc_c", "CX_BAKEENC_LAYER 1", "")
        }
        (PASS_FOG, fog::SLOT_LIGHT) => Dispatch::held("vk vfog light", "cx_vfog_cs"),
        (PASS_FOG, fog::SLOT_SUM) => Dispatch::held("vk vfog integrate", "cx_vfogsum_cs"),
        (PASS_WEATHER, weather::SLOT_CULL) => {
            Dispatch::defined("vk weather cull", "cx_wx_cull_cs", REC_CAP_DEFINE, "CX_WX_WAVE 1")
        }
        (PASS_WX_SURFACE, n) => {
            let (label, file) = *SURFACE.get(n as usize)?;
            Dispatch::held(label, file)
        }
        (PASS_SNOW_SHEET, snow_sheet::SLOT_VERTICES) => Dispatch::held("vk near snow surface", "cx_snowsheet_c"),
        (PASS_AIR, air::SLOT_DUST) => Dispatch::defined("vk air dust", "cx_airdust_cs", AIR_DIV, ""),
        (PASS_SKY_VIEW, sky_view::SLOT_BAKE) => Dispatch::untold("vk sky bake", "cx_skybake", false),
        (PASS_PROBE, probe::SLOT_BOX) => Dispatch::untold("vk probe box chain", "cx_probe_box_c", false),
        (PASS_PROBE, probe::SLOT_GGX) => Dispatch::untold("vk probe GGX prefilter", "cx_probe_ggx", true),
        (PASS_PROBE, probe::SLOT_SH) => Dispatch::untold("vk probe SH9 projection", "cx_probe_sh", false),
        (PASS_OWNED, OWNED_GRASS) => {
            Dispatch { label: "vk grass scatter", file: "cx_grass_c", who: Who::Renderer, made: Made::Scatter }
        }
        (PASS_OWNED, OWNED_TUFTS) => {
            Dispatch { label: "vk grass tufts", file: "cx_grasstuft_c", who: Who::Renderer, made: Made::Scatter }
        }
        (PASS_OWNED, OWNED_SPILL) => Dispatch::plain(Who::Renderer, "vk spill", "cx_spill_cs", Plain::File),
        (PASS_OWNED, n) => {
            let (label, file) = *OWNED.get(n as usize)?;
            Dispatch::held(label, file)
        }
        _ => return None,
    })
}

/// The single-pass downsampler, and the deferred walk.
const SPD: &str = "cx_spd_c";
const WALK: &str = "cx_deferred_cs";

/// The weather surface's stages, by slot.
const SURFACE: [(&str, &str); 8] = [
    ("vk weather map scatter", "cx_wx_scat_c"),
    ("vk weather map integrate", "cx_wx_int_c"),
    ("vk weather shelter cache", "cx_wx_shel_c"),
    ("vk weather noise tile", "cx_wx_noise_c"),
    ("vk weather ripple tile", "cx_wx_ripl_c"),
    ("vk weather snow downsample", "cx_wx_snowdn_c"),
    ("vk weather snow blur", "cx_wx_snowblur_c"),
    ("vk weather lump tile", "cx_wx_clump_c"),
];

/// The grass's scatter, in [`PASS_OWNED`] past the stages of [`OWNED`].
const OWNED_GRASS: u8 = OWNED.len() as u8;
/// The free fluids' screen pass, after it: its push block is no held stage's.
const OWNED_SPILL: u8 = OWNED_GRASS + 1;
/// The frame's answers for each tuft of the grass's blades, over the records its scatter left.
const OWNED_TUFTS: u8 = OWNED_SPILL + 1;

/// The dispatches the shim records itself, by their slot in [`PASS_OWNED`] (the shim's `ProgOwned`).
const OWNED: [(&str, &str); 20] = [
    ("vk weather splash prepass", "cx_splash_cs"),
    ("vk mover debt apply", "cx_moverapply"),
    ("vk fluid fft init", "cx_flfft_init_cs"),
    ("vk fluid fft spec", "cx_flfft_spec_cs"),
    ("vk fluid fft h", "cx_flfft_h_cs"),
    ("vk fluid fft v", "cx_flfft_v_cs"),
    ("vk fluid fft pack", "cx_flfft_pack_cs"),
    ("vk fluid obstacle", "cx_flobs_cs"),
    ("vk fluid obs diffuse", "cx_flobs_diff_cs"),
    ("vk fluid obs apply", "cx_flobs_up_cs"),
    ("vk fluid flow iter", "cx_flflow_it_cs"),
    ("vk fluid flow grad", "cx_flflow_gr_cs"),
    ("vk fluid ns adv", "cx_flns_adv_cs"),
    ("vk fluid ns div", "cx_flns_div_cs"),
    ("vk fluid ns sor", "cx_flns_sor_cs"),
    ("vk fluid ns prj", "cx_flns_prj_cs"),
    ("vk fluid rip", "cx_flrip_cs"),
    ("vk fluid ground wet", "cx_flwet_cs"),
    ("vk fluid particles cs", "cx_flpart_cs"),
    ("vk fluid bob", "cx_flbob_cs"),
];

/// What the host fills and binds of a dispatch it records itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// The loose block's bytes, rounded to 16; 0 for none.
    pub bytes: i32,
    /// Its members, one for each loose uniform the translation declares; empty for no block.
    pub members: Vec<MemberLayout>,
}

impl Layout {
    /// The block `spirv` lays out for the uniforms `loose`; none for an author's module that keeps no such block.
    pub fn of(loose: &[GlslLooseOut], spirv: &[u8]) -> Self {
        let words: Vec<u32> = spirv.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        let mut members = vec![MemberLayout { offset: 0, size: 0 }; loose.len()];
        let at = VK_UNIFORM_BASE + GLSL_LOOSE_BINDING;
        let r = reflect_block(&words, STORAGE_UNIFORM, 0, at, members.len(), &mut members);
        if r.found == 0 { Self::default() } else { Self { bytes: r.block_bytes, members } }
    }

    /// Where the member `name` of `t` starts; -1 for a block without it.
    pub fn offset(&self, t: &GlslProgramOut, name: &str) -> i32 {
        t.loose.iter().zip(&self.members).find(|(l, _)| l.name == name).map_or(-1, |(_, m)| m.offset)
    }
}

/// What a pass is offered: a compute stage in `a`, or a pair's two. Empty for a text that did not build.
#[derive(Clone, Copy, Debug)]
pub struct Offer<'a> {
    pub label: &'a str,
    pub a: &'a [u8],
    pub b: &'a [u8],
    pub declares: &'a GlslProgramOut,
    pub layout: &'a Layout,
    /// There is no other text after it, so a refusal is for good.
    pub last: bool,
}

/// Adds `binding` to a layout's `slots`, counting past what they hold.
pub fn note(slots: &mut [u32], n: &mut i32, binding: u32) {
    if let Some(s) = slots.get_mut(*n as usize) {
        *s = binding;
    }
    *n += 1;
}

/// How a load went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// 0, or the refusal code the pass answered last.
    pub code: u32,
    /// How many overrides were lost on the way, each counted under the dispatch's label.
    pub lost: u32,
    /// It is an override's, or an author's module: it may write every pixel regardless of who reads it.
    pub external: bool,
    /// The program the caller owns, where it asked for one.
    pub pipe: PipelineId,
    pub declares: GlslProgramOut,
    pub layout: Layout,
}

/// A text's modules.
pub(super) struct Built {
    a: Vec<u8>,
    b: Vec<u8>,
    authored: bool,
}

/// The author's module when `text` has one that can stand in for a stage of `kind`; either way it is said.
fn module(d: &Dispatch, text: &Text, label: &str, kind: Kind, t: &GlslProgramOut, log: &mut dyn Log) -> Option<Vec<u8>> {
    let (m, file) = (text.module.as_ref()?, d.file);
    if let Some(why) = authored::refusal(m, kind, &t.opaques) {
        log.always(&format!(
            "shader override: {file}.shd is a SPIR-V module Alloy REFUSES -- {why}. {label} builds from the stage this \
             extender ships; see docs/shader-overrides.md"
        ));
        return None;
    }
    log.always(&format!(
        "shader override: {file}.shd is a SPIR-V module Alloy accepts ({} bytes) -- it IS {label}, and none of the text \
         machinery ran for it",
        m.len()
    ));
    Some(m.clone())
}

/// Builds `t`, `text`'s translation; `Err` is what the log says after the dispatch's label. Any thread: it takes no
/// resource chain.
pub(super) fn build(d: &Dispatch, text: &Text, t: &GlslProgramOut, with: &dyn Compiler, log: &mut dyn Log) -> Result<Built, String> {
    if let Some(e) = &t.error {
        return Err(format!("did not translate -- {e}"));
    }
    if let Some(why) = d.loose(t) {
        return Err(why);
    }
    let label = d.label;
    let mut one = |src: &str, name: &str, kind, stands: Option<Kind>| {
        if let Some(m) = stands.and_then(|k| module(d, text, name, k, t, log)) {
            return Ok((m, true));
        }
        with.compile(&src.replace("gl_VertexID", "gl_VertexIndex"), name, kind).map(|m| (m, false))
    };
    let refused = |e| format!("did not compile -- {e}");
    if matches!(d.made, Made::Pair { .. }) {
        // both are compiled whatever the first one's fate, so a second build of either finds it cached
        let v = one(&t.vs, &format!("{label} vs"), ShaderKind::Vertex, None);
        let f = one(&t.fs, &format!("{label} fs"), ShaderKind::Fragment, Some(Kind::Fragment));
        let (a, (b, authored)) = (v.map_err(refused)?.0, f.map_err(refused)?);
        return Ok(Built { a, b, authored });
    }
    if t.cs.is_empty() {
        return Err(refused("the stage's text has no base to replace".into()));
    }
    let (a, authored) = one(&t.cs, label, ShaderKind::Compute, Some(Kind::Compute)).map_err(refused)?;
    Ok(Built { a, b: Vec::new(), authored })
}

/// Offers `d`'s texts through `take` until one is taken: `next`'s for [`From::Chain`], then, when that was an override's
/// and is lost, its text for [`From::Shipped`]. The pass is always told when there is nothing more to try.
pub fn climb(
    d: &Dispatch,
    next: &mut dyn FnMut(From, &mut dyn Log) -> Resolved,
    device: DeviceOpts,
    with: &dyn Compiler,
    take: &mut dyn FnMut(&Offer) -> u8,
    log: &mut dyn Log,
) -> Loaded {
    let (who, label) = (d.who.name(), d.label);
    let mut out = Loaded { code: u32::from(Refusal::BadArg.code()), ..Loaded::default() };
    let (none, empty) = (GlslProgramOut::default(), Layout::default());
    let nothing = |last| Offer { label, a: &[], b: &[], declares: &none, layout: &empty, last };
    let mut told = false;
    for from in [From::Chain, From::Shipped] {
        let r = next(from, log);
        out.lost += u32::from(r.stood_down);
        let Some(text) = r.text else { break };
        let last = !text.over;
        let t = dispatch::translate(d, &text, device);
        match build(d, &text, &t, with, log) {
            Ok(b) => {
                let layout = Layout::of(&t.loose, &b.a);
                told |= last;
                out.code = u32::from(take(&Offer { label, a: &b.a, b: &b.b, declares: &t, layout: &layout, last }));
                if out.code == 0 {
                    if matches!(d.made, Made::Held { told: true, .. } | Made::Scatter) {
                        let (members, opaques) = (layout.members.len(), t.opaques.len());
                        log.info(&format!(
                            "{who}: {label} is built -- {members} loose members, {opaques} declarations"
                        ));
                    }
                    (out.external, out.declares, out.layout) = (text.over || b.authored, t, layout);
                    return out;
                }
            }
            Err(why) => {
                log.always(&format!("{who}: {label} {why}"));
                if !last && d.offers_nothing() {
                    out.code = u32::from(take(&nothing(false)));
                }
            }
        }
        if last {
            break;
        }
        log.always(&d.lost());
        out.lost += u32::from(d.counts());
    }
    if !told {
        out.code = u32::from(take(&nothing(true)));
    }
    out
}

/// Hands one program to the pass, or to the seam when it is set; with neither a device nor a seam it is refused.
fn hand(dev: Option<&impl PassDevice>, pass: u8, slot: u32, o: &Offer) -> u8 {
    if let Some(code) = slots::seam_slot(pass, slot, o.label, o.a, o.b, o.last) {
        return code;
    }
    let Some(dev) = dev else { return Refusal::BadArg.code() };
    let Ok(slot) = u8::try_from(slot) else { return status::BAD_SLOT };
    crate::load_program(dev, pass, slot, o)
}

/// Makes a pipeline of `o` for a caller that owns it, as the pass's own load would.
pub(super) fn own(dev: Option<&impl PassDevice>, pass: u8, slot: u32, o: &Offer, pipe: &mut PipelineId) -> u8 {
    if let Some(code) = slots::seam_slot(pass, slot, o.label, o.a, o.b, o.last) {
        return code;
    }
    let refused = Refusal::BadArg.code();
    let Some(dev) = dev.filter(|_| !o.a.is_empty()) else { return refused };
    let made = if o.b.is_empty() {
        dev.compute(o.a, o.label)
    } else {
        ssao::build(dev, slot as u8, o.a, o.b).filter(|_| pass == PASS_SSAO).ok_or(Refusal::BadArg)
    };
    match made {
        Ok(p) => {
            *pipe = p;
            0
        }
        Err(r) => r.code(),
    }
}

/// Loads dispatch slot `slot` of `pass` made at `at`, into its pass or, `owned`, as a pipeline of the caller's.
pub fn load(
    dev: Option<&impl PassDevice>,
    (pass, slot): (u8, u32),
    at: At,
    owned: bool,
    device: DeviceOpts,
    with: &dyn Compiler,
) -> Loaded {
    let refused = |code: u8| Loaded { code: u32::from(code), ..Loaded::default() };
    if !slots::may_load(dev) {
        return refused(Refusal::BadArg.code());
    }
    let Some(d) = find(pass, slot) else { return refused(status::BAD_SLOT) };
    let sizes = chain::sizes();
    let mut next = |from, log: &mut dyn Log| {
        with_chain(false, |c| dispatch::resolve(&d, at, from, &sizes, c, log))
    };
    let mut pipe = PipelineId::NULL;
    let mut take = |o: &Offer| if owned { own(dev, pass, slot, o, &mut pipe) } else { hand(dev, pass, slot, o) };
    let out = climb(&d, &mut next, device, with, &mut take, &mut HostLog);
    Loaded { pipe, ..out }
}

/// Dispatch slot `slot` of `pass` made at `at` and out of `from`, as Vulkan GLSL; an error in its place says why there
/// is none. Any thread: off the game's the chain is empty.
pub fn text(pass: u8, slot: u32, at: At, from: From, device: DeviceOpts) -> Option<GlslProgramOut> {
    let d = find(pass, slot)?;
    let sizes = chain::sizes();
    let r = with_chain_if_here(false, |c| dispatch::resolve(&d, at, from, &sizes, c, &mut HostLog));
    Some(match r.text {
        Some(t) => dispatch::translate(&d, &t, device),
        None => GlslProgramOut { error: Some("record contract".into()), ..GlslProgramOut::default() },
    })
}

/// Vulkan GLSL `src` as slot `slot` of `pass`, a compute one, would build it: the module, and whether it is an author's for
/// the slot's file rather than compiled. For the checks. Game thread.
pub fn stage(pass: u8, slot: u32, src: &str, device: DeviceOpts, with: &dyn Compiler) -> Result<(Vec<u8>, bool), String> {
    let d = find(pass, slot).filter(|d| !matches!(d.made, Made::Pair { .. })).ok_or("no such compute slot")?;
    let module = with_chain(false, |c| c.module(d.file));
    let text = Text { src: src.into(), module, ..Text::default() };
    // the text is already Vulkan's: only what it declares is wanted of the translation
    let t = GlslProgramOut { cs: src.into(), ..dispatch::translate(&d, &text, device) };
    build(&d, &text, &t, with, &mut HostLog).map(|b| (b.a, b.authored))
}

// whole shipped stages go through the translator there, which is safe code: a minute each under Miri
#[cfg(all(test, not(miri)))]
mod tests;
