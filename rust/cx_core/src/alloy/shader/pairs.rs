//! The programs of a server's own stages: a content pair, the `customShaderVS` and `customShaderFS` a `.mtr` names, spliced
//! into the lit stages ([`read`]) and drawn as one of seven variants ([`Variant`]); and a sky pair, spliced into the sky's
//! ([`sky`]). Reading a pair asks the resource chain and is the game thread's; its texts then translate on any
//! ([`translate`]).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::Log;
use super::content::{Half, NATIVE, Param, SURFACE_LIB, VERTEX_LIB};
use super::dispatch::DRAW_FLOATS;
use super::edits::{BINDLESS_PROLOGUE, after_version, deferred, deferred_no_sun, define, without_sun_soft};
use super::overrides::{self, Source};
use super::program::{self, DeviceOpts, Id, Key, Opts, Variant as Form};
use super::slots::{DRAW_STORAGE, StageImage, stage_units};
use super::source::{END_MARK, LIB_MARK, get, units};
use super::splice::{self, Ask, RESREF_CHARS, chain_text};
use super::surfaces::Surfaces;
use super::tokens::{self, Sizes};
use super::units::Units;
use crate::alloy::core::content_programs::ac_find_lib_region;
use crate::alloy::core::content_stage::ac_stock_shaped;
use crate::alloy::core::renderer_contract::ac_record_safe;
use crate::graphics::vk::glsl::{GlslProgramOut, glsl_translate_graphics};
use crate::graphics::vk::spirv_exact;

/// The define a native half compiles under.
const NATIVE_DEFINE: &str = "CX_NATIVE 1";
/// What a region compiles to when its half is refused: no body.
const SURFACE_STUB: &str = "bool CxHostSurface(int feat) { return false; }\n";
const VERTEX_STUB: &str = "bool CxHostVertex(CxDraw d, int id, int bb) { return false; }\n";
/// What a lit stage that fills the G-buffer calls: only one gives a pair its deferred twin.
const WRITES_GBUFFER: &str = "CxGbufWrite(g)";

const CONTENT: &str = "// $VANILLA-CONTENT ";
const CONTENT_VS: &str = "// $VANILLA-CONTENT-VS ";
const SKY: &str = "// $VANILLA-SKY ";
const SKY_VS: &str = "// $VANILLA-SKY-VS ";

/// Which of a content pair's programs, numbered as the shim's `ContentVariant`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Variant {
    /// Lit where it is drawn, with one sun tap and no hot light: water, blended and forward-only parts.
    Forward,
    Deferred,
    /// The prepass's, for a pair that places or cuts its own depth.
    Depth,
    Caster,
    CasterLayer,
    /// Writes the ground decal layer from the pair's own body.
    Decal,
    /// [`Self::Deferred`] without the sun, which `cx_defsun_cs` adds once per visible pixel.
    DeferredNoSun,
}

impl Variant {
    pub const ALL: [Self; 7] = [
        Self::Forward,
        Self::Deferred,
        Self::Depth,
        Self::Caster,
        Self::CasterLayer,
        Self::Decal,
        Self::DeferredNoSun,
    ];

    pub fn of(n: u32) -> Option<Self> {
        Self::ALL.get(n as usize).copied()
    }

    /// It fills the G-buffer.
    pub const fn deferred(self) -> bool {
        matches!(self, Self::Deferred | Self::DeferredNoSun)
    }

    /// Is there a text of it for frames of surfaces `on`?
    pub fn takes(self, on: Surfaces) -> bool {
        self.deferred() || on == Surfaces::Any
    }

    /// A part on screen waits for it, not only the prepass or a shadow map.
    pub const fn on_screen(self) -> bool {
        matches!(self, Self::Forward | Self::Deferred | Self::Decal | Self::DeferredNoSun)
    }

    /// It draws into a shadow map: that keeps GL's window depth and takes no wash batch, whose pull every other one adds.
    const fn casts(self) -> bool {
        matches!(self, Self::Caster | Self::CasterLayer)
    }

    /// A pair's texts as this one compiles them.
    fn texts(self, vs: &str, fs: &str) -> (String, String) {
        const CAST: &str = "#define CX_CAST 1\n#define CX_DEPTH_ONLY 1\n";
        match self {
            Self::Forward => {
                (vs.into(), after_version(&without_sun_soft(fs), "#define CX_BLENDED_LIT 1\n#define CX_NO_HOT 1\n"))
            }
            Self::Deferred => (vs.into(), deferred(fs)),
            Self::Depth => (vs.into(), define(fs, "CX_DEPTH_ONLY 1")),
            Self::Caster => (define(vs, "CX_CAST 1"), after_version(fs, CAST)),
            Self::CasterLayer => (define(vs, "CX_CAST_LAYER 1"), after_version(fs, CAST)),
            Self::Decal => (vs.into(), define(fs, "CX_DECAL_WRITE 1")),
            Self::DeferredNoSun => (vs.into(), deferred_no_sun(fs)),
        }
    }
}

/// A pair as it runs: each half by its own name or, where the chain has one, its native stage's.
#[derive(Clone, Copy, Debug)]
pub struct Names<'a> {
    pub vs: &'a str,
    pub fs: &'a str,
    /// Which of the two are native stages.
    pub native: (bool, bool),
    /// The sky engine's: its fragment half over the whole view ([`COVER_VS`]) instead of over a dome's mesh. Its vertex half is empty.
    pub cover: bool,
}

/// A content pair that runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pair {
    /// Its texts, spliced and sized: every variant's start.
    pub vs: String,
    pub fs: String,
    /// What each half was translated to, without its text; `None` for a half that adds nothing to the stock one, which is the
    /// lit stage's own.
    pub vertex: Option<Half>,
    pub fragment: Option<Half>,
    /// The lit stage in use can fill the G-buffer.
    pub deferred: bool,
}

/// What a content pair is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    Pair(Pair),
    /// Both halves add nothing to their stock counterparts: the plain lit path is its shading.
    Plain,
    /// It cannot run, and why.
    Refused(String),
}

/// `lit` with its library `lib` replaced by a region under `mark` that names half `own` and then `other`, `stub` what stands
/// there when the half is refused. `None` when it carries no such library.
fn region(lit: &str, lib: &str, mark: &str, (own, other): (&str, &str), stub: &str) -> Option<String> {
    let (open, close) = (format!("{LIB_MARK}{lib}\n"), format!("{END_MARK}{lib}\n"));
    let at = ac_find_lib_region(lit.as_bytes(), open.as_bytes(), close.as_bytes());
    if at.found == 0 {
        return None;
    }
    let (head, tail) = (&lit[..at.open_start as usize], &lit[at.close_end as usize..]);
    Some([head, mark, own, " ", other, "\n", stub, "// $VANILLA-END\n", tail].concat())
}

struct Ctx<'a> {
    what: &'a str,
    host: bool,
    sizes: &'a Sizes,
    chain: &'a mut dyn Source,
    log: &'a mut dyn Log,
}

impl Ctx<'_> {
    /// A stage as it compiles, and what its region's half became.
    fn finish(&mut self, src: &str) -> (String, Option<Half>) {
        let swapped = overrides::lib(src, self.chain, self.what, false, self.log);
        let src = swapped.as_deref().unwrap_or(src);
        let ask = Ask { what: self.what, quiet: false, from_content: true, host: self.host };
        match splice::splice(src, ask, self.chain, self.log) {
            Some(mut s) => (tokens::expand(&s.text, self.sizes), s.halves.pop()),
            None => (tokens::expand(src, self.sizes), None),
        }
    }
}

/// Reads content pair `n` into the lit stages. `host` off leaves its regions at their stubs. Game thread.
pub fn read(n: Names, host: bool, sizes: &Sizes, chain: &mut dyn Source, log: &mut dyn Log) -> Read {
    let mut stock = [false; 2];
    for (at, half) in [n.vs, n.fs].into_iter().enumerate() {
        let Some(text) = chain_text(half, chain, log) else {
            return Read::Refused(format!("{half}.shd is not in the resource chain"));
        };
        stock[at] = ac_stock_shaped(&text, at == 1);
    }
    let [vs_stock, fs_stock] = stock;
    if vs_stock && fs_stock {
        return Read::Plain;
    }
    let lit = Key { id: Id::ContentLit, variant: Form::PLAIN };
    let lit = match program::resolve(lit, Opts { embedded: false, quiet: false, sizes }, chain, log) {
        Ok(t) => t,
        Err(why) => return Read::Refused(why.into()),
    };
    let vs = if vs_stock { Some(lit.vs) } else { region(&lit.vs, VERTEX_LIB, CONTENT_VS, (n.vs, n.fs), VERTEX_STUB) };
    let fs = if fs_stock { Some(lit.fs) } else { region(&lit.fs, SURFACE_LIB, CONTENT, (n.fs, n.vs), SURFACE_STUB) };
    let lacks = if vs.is_none() { VERTEX_LIB } else { SURFACE_LIB };
    let Some((mut vs, mut fs)) = vs.zip(fs) else {
        return Read::Refused(format!(
            "the lit stage in use carries no {lacks} region to host it in (a content override of the lit stage that predates \
             hosting)"
        ));
    };
    if !vs_stock {
        // a content vertex half samples by the record's handles; the lit vertex stage samples nothing
        vs = after_version(&vs, BINDLESS_PROLOGUE);
    }
    for (text, native) in [(&mut vs, n.native.0), (&mut fs, n.native.1)] {
        if native {
            *text = define(text, NATIVE_DEFINE);
        }
    }
    let deferred = fs.contains(WRITES_GBUFFER);
    let what = format!("Alloy content pair {}/{}", n.vs, n.fs);
    let mut c = Ctx { what: &what, host, sizes, chain, log };
    let ((vs, vertex), (fs, fragment)) = (c.finish(&vs), c.finish(&fs));
    if host {
        if let Some(why) = [&vertex, &fragment].into_iter().flatten().find_map(|h| h.refused.clone()) {
            return Read::Refused(why);
        }
        if vertex.is_some() == vs_stock || fragment.is_some() == fs_stock {
            return Read::Refused("its halves did not translate (the lines above say why)".into());
        }
    }
    Read::Pair(Pair { vs, fs, vertex, fragment, deferred })
}

/// The images native stages declare, from the shim's list: a line each, the name after a digit that is 1 for one with last
/// frame's half and 2 for a volume, or both.
pub fn images(list: &str) -> Vec<StageImage<'_>> {
    list.lines()
        .filter_map(|l| {
            let bits = l.bytes().next()?.wrapping_sub(b'0');
            Some(StageImage { name: l.get(1..)?, history: bits & 1 != 0, volume: bits & 2 != 0 })
        })
        .collect()
}

/// `table` with the images of `list` that `vs` or `fs` declare.
fn with_images(table: Units, vs: &str, fs: &str, list: &str) -> Result<BTreeMap<String, u32>, String> {
    let images = images(list);
    if images.is_empty() {
        return Ok(table.table());
    }
    stage_units(table.table(), &[vs, "\n", fs].concat(), &images, DRAW_STORAGE)
}

/// Why a text has no program: a half is refused, or an image of its native halves cannot be bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoProgram(pub String);

/// The `v` program of the pair of `vs` and `fs` ([`Pair`]) as Vulkan GLSL, `list` the images its native halves declare; one
/// that fills the G-buffer cut for frames of surfaces `on`. A server's stage is compiled with exact arithmetic. `Err` when
/// those images cannot be bound. Any thread.
pub fn translate(
    vs: &str,
    fs: &str,
    v: Variant,
    on: Surfaces,
    list: &str,
    device: DeviceOpts,
) -> Result<GlslProgramOut, NoProgram> {
    let (vs, mut fs) = v.texts(vs, fs);
    if v.takes(on) {
        fs = on.cut(&fs);
    }
    let units = with_images(Units::World, &vs, &fs, list).map_err(NoProgram)?;
    let mut out = glsl_translate_graphics(&vs, &fs, &units, v.casts(), &[], 0, !v.casts(), device.scalar_blocks);
    spirv_exact::mark(&mut out);
    Ok(out)
}

/// The sky's own fragment stage, and the region in it a whole stage goes in.
const SKY_STAGE: &str = "cx_sky_fs";
const SKY_REGION: &str = "// $VANILLA-MAIN $SKYFS$";
const LIT_VS: &str = "cx_ownlit_vs";
const PLAIN_VS: &str = "cx_own_vs";
/// The vertex stage of a sky that covers the view, which reads no mesh and no draw record. Never an override's: the pass draws
/// it without a vertex buffer.
const COVER_VS: &str = "cx_skycover_v";

/// A sky pair's two stages as GL would compile them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sky {
    pub vs: String,
    pub fs: String,
    /// The `.mtr` parameters its uniforms carry.
    pub params: Vec<Param>,
    /// Why there is no program of them.
    pub refused: Option<String>,
}

fn slot_indexed(src: &str) -> bool {
    !src.contains("gl_DrawID") || src.contains("CxSlot(uDrawBase + gl_DrawID)")
}

fn record_safe(src: &str) -> bool {
    ac_record_safe(src.as_bytes(), b"CxDraw", DRAW_FLOATS) && slot_indexed(src)
}

/// What the log calls sky pair `n`.
fn sky_label(n: Names) -> String {
    let fs = if n.fs.is_empty() { "stock" } else { n.fs };
    let vs = if n.vs.is_empty() { String::new() } else { format!("{}/", n.vs) };
    let how = if n.native.0 || n.native.1 { ", native, linear HDR" } else { "" };
    format!("AlloyRenderer sky program ({vs}{fs}{how})")
}

/// Sky pair `n` in the sky's stages ahead of their splice, an empty half the stock one; `None`, said, when a half is not in
/// the resource chain, which is no sky for the area. Game thread.
pub fn sky_stages(n: Names, chain: &mut dyn Source, log: &mut dyn Log) -> Option<(String, String)> {
    if n.vs.is_empty() && n.fs.is_empty() {
        return None;
    }
    let halves = [(n.vs, n.native.0), (n.fs, n.native.1)].map(|(h, native)| (h, if native { NATIVE.len() } else { 0 }));
    if halves.iter().any(|(h, prefix)| units(h) > RESREF_CHARS + prefix) {
        return None;
    }
    for half in [n.vs, n.fs].into_iter().filter(|h| !h.is_empty()) {
        if chain_text(half, chain, log).is_none() {
            log.always(&format!(
                "SkyStage: {half}.shd is not in the resource chain (or alloy.vanillabridge=0) -- the sky cannot be compiled \
                 here and is NOT DRAWN (nothing else draws the sky)"
            ));
            return None;
        }
    }
    let what = sky_label(n);
    Some((sky_vertex(n, &what, chain, log)?, sky_fragment(n, &what, chain, log)))
}

fn sky_vertex(n: Names, what: &str, chain: &mut dyn Source, log: &mut dyn Log) -> Option<String> {
    if n.cover {
        return Some(get(&format!("{COVER_VS}.glsl"), log));
    }
    let host = if n.vs.is_empty() { PLAIN_VS } else { LIT_VS };
    let own = get(&format!("{host}.glsl"), log);
    let over = chain.shd(host).text();
    let mut base = over.as_deref().unwrap_or(&own);
    if n.vs.is_empty() {
        if over.is_some() && !record_safe(base) {
            log.info(&format!(
                "{what}: the {host} override does not declare the per-draw record -- the sky takes the embedded vertex stage"
            ));
            base = &own;
        }
        return Some(base.into());
    }
    if over.is_some() && !(record_safe(base) && overrides::blocks_safe(&own, base, log)) {
        log.info(&format!("{what}: the {host} override breaks vertex host contracts -- the sky takes the embedded vertex stage"));
        base = &own;
    }
    let hosted = |lit: &str| region(lit, VERTEX_LIB, SKY_VS, (n.vs, n.fs), VERTEX_STUB);
    let vs = hosted(base).or_else(|| {
        log.info(&format!(
            "{what}: the {host} override carries no {VERTEX_LIB} region -- the sky takes the embedded vertex stage"
        ));
        hosted(&own)
    })?;
    let vs = after_version(&vs, BINDLESS_PROLOGUE);
    Some(if n.native.0 { define(&vs, NATIVE_DEFINE) } else { vs })
}

fn sky_fragment(n: Names, what: &str, chain: &mut dyn Source, log: &mut dyn Log) -> String {
    let own = get(&format!("{SKY_STAGE}.glsl"), log);
    let over = chain.shd(SKY_STAGE).text();
    let mut base = over.as_deref().unwrap_or(&own);
    if over.is_some() && !overrides::blocks_safe(&own, base, log) {
        log.info(&format!(
            "{what}: the {SKY_STAGE} override violates uniform block contracts -- the sky takes the embedded fragment stage"
        ));
        base = &own;
    }
    if n.fs.is_empty() {
        return base.replace(SKY_REGION, "// stock sky fragment").replace(
            "void CxVanMain() { CxVanOut = vec4(0.0, 0.0, 0.0, 1.0); }",
            "void CxVanMain() { CxVanOut = CxWholeTexel * vec4(uTint, 1.0); }",
        );
    }
    if !base.contains(SKY_REGION) {
        log.info(&format!(
            "{what}: the {SKY_STAGE} override carries no whole-stage region -- the sky takes the embedded fragment stage"
        ));
        base = &own;
    }
    let sep = if n.vs.is_empty() { "" } else { " " };
    let fs = base.replace(SKY_REGION, &[SKY, n.fs, sep, n.vs].concat());
    if n.native.1 { define(&fs, NATIVE_DEFINE) } else { fs }
}

/// Sky pair `n`'s program text; `None` as [`sky_stages`]. Game thread.
pub fn sky(n: Names, sizes: &Sizes, chain: &mut dyn Source, log: &mut dyn Log) -> Option<Sky> {
    let (vs, fs) = sky_stages(n, chain, log)?;
    let label = match (n.vs, n.fs) {
        ("", fs) => fs.into(),
        (vs, "") => format!("{vs}/stock"),
        (vs, fs) => format!("{vs}/{fs}"),
    };
    let what = format!("VkPrograms sky {label}");
    let mut c = Ctx { what: &what, host: true, sizes, chain, log };
    let ((vs, vertex), (fs, fragment)) = (c.finish(&vs), c.finish(&fs));
    let refused = [&vertex, &fragment].into_iter().flatten().find_map(|h| h.refused.clone());
    let params = if refused.is_some() { Vec::new() } else { fragment.or(vertex).map(|h| h.params).unwrap_or_default() };
    Some(Sky { vs, fs, params, refused })
}

/// Sky `s`'s program as Vulkan GLSL, `list` the images its native halves declare, or why it has none. Any thread.
pub fn sky_translate(s: &Sky, list: &str, device: DeviceOpts) -> Result<GlslProgramOut, NoProgram> {
    if let Some(why) = &s.refused {
        return Err(NoProgram(why.clone()));
    }
    let units = with_images(Units::Sky, &s.vs, &s.fs, list).map_err(NoProgram)?;
    let mut out = glsl_translate_graphics(&s.vs, &s.fs, &units, false, &[], 0, false, device.scalar_blocks);
    spirv_exact::mark(&mut out);
    Ok(out)
}
