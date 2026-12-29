//! Which program each pass's slot holds, and loading it: the slot's texts resolved ([`cx_core::alloy::shader::slots`]),
//! built ([`super::build`]) and offered to the pass in turn until it takes one ([`climb`]).
//!
//! **Thread:** the game's, but for [`text`]. **Locks:** none is held while a text is resolved or compiled, or across a
//! callback; a pass's own is taken for the offer alone.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use cx_core::alloy::pass::highlight as hl;
use cx_core::alloy::shader::Log;
use cx_core::alloy::shader::dispatch::At;
use cx_core::alloy::shader::program::DeviceOpts;
use cx_core::alloy::shader::slots::{self, Hosted, Ladder, Made, Rung, Slot, StageImage};
use cx_core::alloy::shader::tokens::Sizes;
use cx_core::graphics::vk::glsl::GlslProgramOut;
use cx_vk::error::Refusal;

use super::build::{BuildError, Built, Compiler, SHIM, Shaderc, build};
use super::source::{self as chain, HostLog, Lent, with_chain, with_chain_if_here};
use crate::device::PassDevice;
use crate::{bloom, cover, gui, oit, post_aux, reflect, resolve, ssr, stack, status};
use crate::{
    PASS_BLOOM, PASS_COVER, PASS_GUI, PASS_HIGHLIGHT, PASS_OIT, PASS_POST_AUX, PASS_RESOLVE, PASS_SSR, PASS_STACK,
};

/// The post stack's stages, by slot.
const STAGES: [Slot; 7] = [
    Slot::stage("gamma", "cx_postgam_fs"),
    Slot::stage("toon", "cx_toon_fs"),
    Slot::stage("sharpen", "cx_sharpen_fs"),
    Slot::stage("vibrance", "cx_vibrance_fs"),
    Slot::stage("fbpost", "cx_fbpost_fs"),
    Slot::stage("taa", "cx_taa_fs"),
    Slot::stage("aa", "cx_smaablend_fs"),
];

const fn interface(label: &'static str, vs: &'static str, fs: &'static str) -> Slot {
    Slot::of(label, vs, fs, Made::Interface)
}

/// The interface's own programs, by id.
const INTERFACE: [Slot; 6] = [
    interface("Alloy GUI", "cx_gui_v", "cx_gui_f"),
    interface("Alloy model view solve", "cx_fullscreen_v", "cx_mvsolve_f"),
    interface("Alloy theme transition", "cx_fullscreen_v", "cx_theme_f"),
    interface("model OIT resolve", "cx_fullscreen_v", "cx_mvoit_f"),
    interface("model coverage seed", "cx_fullscreen_v", slots::COVER_SEED),
    interface("model coverage resolve", "cx_fullscreen_v", "cx_mvcover_f"),
];

/// The program slot `slot` of `pass` holds; `None` for one that is not a slot of the kind loaded here.
pub fn find(pass: u8, slot: u32) -> Option<Slot> {
    let at = u8::try_from(slot).ok()?;
    Some(match (pass, at) {
        (PASS_RESOLVE, resolve::SLOT_RESOLVE) => {
            Slot { tail: true, ..Slot::chain("resolve", "PostChainVk resolve", "cx_resolve_fs", "the resolve") }
        }
        (PASS_BLOOM, bloom::SLOT_DOWN) => {
            Slot::chain("bloom downsample", "PostChainVk bloom downsample", "cx_bloomdn_fs", "bloom downsample")
        }
        (PASS_BLOOM, bloom::SLOT_UP) => {
            Slot::chain("bloom upsample", "PostChainVk bloom upsample", "cx_bloomup_fs", "bloom upsample")
        }
        (PASS_POST_AUX, post_aux::SLOT_TAA) => Slot::shipped("TAA resolve", "cx_taa_f"),
        (PASS_POST_AUX, post_aux::SLOT_COVER) => Slot::shipped("sky coverage", "cx_skycov_f"),
        (PASS_POST_AUX, post_aux::SLOT_SKY_FOG) => Slot::shipped("bare-sky fog", "cx_skyfog_f"),
        (PASS_POST_AUX, post_aux::SLOT_DOF_SKY) => Slot::shipped("dof sky coverage", "cx_dofsky_f"),
        (PASS_POST_AUX, post_aux::SLOT_MOVIE) => Slot::shipped("movie", "cx_movie_vk_f"),
        (PASS_POST_AUX, post_aux::SLOT_OPAQUE) => Slot::shipped("world alpha", "cx_opaque_f"),
        (PASS_POST_AUX, post_aux::SLOT_STEADY_DEPTH) => Slot::shipped("steady depth", "cx_steadydepth_f"),
        (PASS_STACK, stack::SLOT_FUSED) => Slot::FUSED,
        (PASS_STACK, n) if (n as usize) < STAGES.len() => STAGES[n as usize],
        (PASS_STACK, n @ stack::SLOT_SMAA_EDGE..stack::SLOT_SMAA_WEIGHT) => Slot::smaa(true, i32::from(n - stack::SLOT_SMAA_EDGE)),
        (PASS_STACK, n) if (n as usize) < stack::SLOTS => Slot::smaa(false, i32::from(n - stack::SLOT_SMAA_WEIGHT)),
        (PASS_COVER, cover::SLOT_SEED) => Slot::shipped("a2c seed", slots::COVER_SEED),
        (PASS_COVER, cover::SLOT_RESOLVE) => Slot::shipped("a2c resolve", "cx_a2cres_f"),
        (PASS_OIT, oit::SLOT_RESOLVE) => Slot::shipped("oit resolve", "cx_oitresolve_f"),
        (PASS_OIT, oit::SLOT_REACT) => {
            Slot::of("oit reactive", "cx_fullscreen_v", "cx_oitresolve_f", Made::Shipped("CX_OIT_REACT_ONLY 1"))
        }
        (PASS_SSR, ssr::SLOT_TRACE) => Slot::shipped("ssr trace", "cx_ssrtrace_f"),
        (PASS_SSR, ssr::SLOT_RESOLVE) => Slot::shipped("ssr resolve", "cx_ssrres_f"),
        (PASS_SSR, ssr::SLOT_HIST) => Slot::shipped("ssr history", "cx_ssrhist_f"),
        (PASS_HIGHLIGHT, hl::SLOT_COMP) => Slot::shipped("highlight composite", "cx_hilitecomp_f"),
        (PASS_HIGHLIGHT, hl::SLOT_RESOLVE) => Slot::shipped("highlight resolve", "cx_hiliteres_f"),
        (PASS_HIGHLIGHT, hl::SLOT_TRIG) => Slot::shipped("trigger highlight", "cx_hilitetrig_f"),
        (PASS_GUI, n) if u32::from(n) == gui::PROG_SWAP => interface("Alloy area change", "cx_fullscreen_v", "cx_areaswap_f"),
        (PASS_GUI, n) => *INTERFACE.get(n as usize)?,
        _ => return None,
    })
}

/// Which form of a slot's program is wanted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// The slot's own, a dispatch's made at `At`.
    Plain(At),
    /// A dispatch slot's program as a pipeline the caller owns, its pass untouched.
    Owned(At),
    /// The interface program `of` as a model view's front-distance (`front`) or accumulation pass, in a slot of its own.
    Weighted { of: u32, front: bool },
}

impl Form {
    /// From the shim's word: `0xff` the slot's own, `0x3ff` a pipeline of the caller's, both with [`at`]'s half above;
    /// `0x1ff` the front-distance and `0x2ff` the accumulation pass of the interface program in the high half.
    pub const fn of(word: u32) -> Option<Self> {
        let high = word >> 16;
        match (word & 0xffff, at(high)) {
            (0xff, Some(at)) => Some(Self::Plain(at)),
            (0x3ff, Some(at)) => Some(Self::Owned(at)),
            (0x1ff, _) => Some(Self::Weighted { of: high, front: true }),
            (0x2ff, _) => Some(Self::Weighted { of: high, front: false }),
            _ => None,
        }
    }
}

/// What a dispatch's text is made at, from the shim's half word: the workgroup's side, then a bit for a device with wave
/// operations and one for packed bloom levels.
const fn at(half: u32) -> Option<At> {
    const WAVE: u32 = 0x1000;
    const PACKED: u32 = 0x2000;
    if half & !(0xfff | WAVE | PACKED) != 0 {
        return None;
    }
    Some(At { side: half & 0xfff, wave: half & WAVE != 0, packed: half & PACKED != 0 })
}

/// How a load went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// 0, the refusal code the pass answered, or [`NOTHING`].
    pub code: u32,
    /// The overrides lost on the way, each by the name it is counted under.
    pub lost: Vec<String>,
    /// What the program that loaded declares.
    pub declared: GlslProgramOut,
}

/// [`Loaded::code`]: the slot has no text for this module, so nothing was offered.
pub const NOTHING: u32 = 0x100;

const BAD: u32 = Refusal::BadArg.code() as u32;

/// Offers `ladder`'s texts through `take` until one is taken. `take` is handed empty modules for a text that did not build,
/// so the pass's slot learns of the refusal the same way, and whether it is the last.
pub fn climb(
    slot: &Slot,
    ladder: &Ladder,
    images: &[StageImage],
    sizes: &Sizes,
    device: DeviceOpts,
    with: &dyn Compiler,
    take: &mut dyn FnMut(&reflect::Source, bool) -> u8,
    log: &mut dyn Log,
) -> Loaded {
    let mut out = Loaded { code: NOTHING, ..Loaded::default() };
    if ladder.refused {
        out.lost.push(slot.note());
    }
    let name = slot.name();
    for (i, rung) in ladder.rungs.iter().enumerate() {
        if i > 0 {
            out.lost.push(slot.note());
            log.always(&slot.lost());
        }
        let code = match slots::translate(slot, rung, images, sizes, device, log) {
            Ok(t) => {
                let code = offer(&t, &name, rung.last, with, take, log);
                out.declared = t;
                code
            }
            Err(why) => {
                log.always(&format!("PostChainVk: {name} -- {why}"));
                take(&Built::default().source(&name), rung.last)
            }
        };
        out.code = u32::from(code);
        if code == 0 {
            break;
        }
    }
    out
}

/// Builds `t` and offers it: what the pass answered.
fn offer(
    t: &GlslProgramOut,
    name: &str,
    last: bool,
    with: &dyn Compiler,
    take: &mut dyn FnMut(&reflect::Source, bool) -> u8,
    log: &mut dyn Log,
) -> u8 {
    match build(t, name, with) {
        Ok(b) => {
            let code = take(&b.source(name), last);
            if code != 0 {
                log.always(&format!("ReflectedProgram: {name} was REFUSED by its pass ({code})"));
            }
            code
        }
        Err(e) => {
            let (what, why) = match &e {
                BuildError::Text(w) => ("translate", w),
                BuildError::Compile(w) => ("compile", w),
            };
            log.always(&format!("ReflectedProgram: {name} did not {what} -- {why}"));
            take(&Built::default().source(name), last)
        }
    }
}

/// One program on its way to its pass, as the self-checks' seam sees it.
#[repr(C)]
pub struct Offered {
    pub label: Lent,
    /// The modules: a compute stage alone in `a`, a pair's vertex and fragment stages; empty for a text that did not build.
    pub a: Lent,
    pub b: Lent,
    /// The Vulkan GLSL the two are of, for one of the table's programs ([`crate::PASS_PROGRAMS`]).
    pub a_text: Lent,
    pub b_text: Lent,
    pub slot: u32,
    pub pass: u8,
    pub last: u8,
}

/// Self-check seam: takes each program in place of its pass, and answers the pass's code.
pub type TakeFn = unsafe extern "C" fn(*const Offered) -> u8;

/// Sets the seam, or takes it away.
pub fn set_taker(f: Option<TakeFn>) {
    SHIM.lock().taker = f;
}

/// What the seam answers for a program; `None` while it is not set.
pub(super) fn seam(o: &Offered) -> Option<u8> {
    let f = SHIM.lock().taker?;
    // SAFETY: the shim's callback reads each text for its length, for the call only
    Some(unsafe { f(o) })
}

/// [`seam`] for a pass's slot.
pub(super) fn seam_slot(pass: u8, slot: u32, label: &str, a: &[u8], b: &[u8], last: bool) -> Option<u8> {
    let (label, a, b) = (Lent::of(label), Lent::bytes(a), Lent::bytes(b));
    seam(&Offered { label, a, b, a_text: Lent::of(""), b_text: Lent::of(""), slot, pass, last: u8::from(last) })
}

/// Hands one program to the pass, or to the seam when it is set; with neither a device nor a seam it is refused.
fn hand(dev: Option<&impl PassDevice>, pass: u8, slot: u32, src: &reflect::Source, accum: bool, last: bool) -> u8 {
    if let Some(code) = seam_slot(pass, slot, src.label, src.vs, src.fs, last) {
        return code;
    }
    let Some(dev) = dev else { return Refusal::BadArg.code() };
    if pass == PASS_GUI {
        return gui::GUI.lock().load(dev, slot, src, accum, last);
    }
    u8::try_from(slot).map_or(status::BAD_SLOT, |s| crate::load_reflected(dev, pass, s, src, last))
}

/// Whether a load may run at all: on the game's thread, with a device or the seam to take it.
pub(super) fn may_load(dev: Option<&impl PassDevice>) -> bool {
    chain::on_game_thread() && (dev.is_some() || SHIM.lock().taker.is_some())
}

/// Loads slot `slot` of `pass`: the overrides first, then, said, the shipped text. `hosted` is the text of the post stack's
/// hosted stage.
pub fn load(
    dev: Option<&impl PassDevice>,
    pass: u8,
    slot: u32,
    hosted: Option<Hosted>,
    device: DeviceOpts,
) -> Loaded {
    let refused = |code| Loaded { code, ..Loaded::default() };
    if !may_load(dev) {
        return refused(BAD);
    }
    let Some(s) = find(pass, slot) else { return refused(u32::from(status::BAD_SLOT)) };
    let sizes = chain::sizes();
    let ladder = with_chain(false, |c| slots::resolve(&s, hosted, &sizes, c, &mut HostLog));
    let images = hosted.and_then(|h| h.images).unwrap_or(&[]);
    let mut took = usize::MAX;
    let mut offers = 0;
    let mut take = |src: &reflect::Source, last| {
        let code = hand(dev, pass, slot, src, false, last);
        if code == 0 {
            took = offers;
        }
        offers += 1;
        code
    };
    let out = climb(&s, &ladder, images, &sizes, device, &Shaderc, &mut take, &mut HostLog);
    if pass == PASS_GUI
        && let Some(r) = ladder.rungs.get(took)
    {
        gui::GUI.lock().keep_text(slot, &r.vs, &r.fs);
    }
    out
}

/// Interface program `of` in slot `id` as a model view's weighted pass; [`NOTHING`] when it has no stages to make one from.
pub fn load_weighted(
    dev: Option<&impl PassDevice>,
    id: u32,
    of: u32,
    front: bool,
    device: DeviceOpts,
) -> Loaded {
    if !may_load(dev) {
        return Loaded { code: BAD, ..Loaded::default() };
    }
    weighted(dev, id, of, front, device, &Shaderc)
}

fn weighted(
    dev: Option<&impl PassDevice>,
    id: u32,
    of: u32,
    front: bool,
    device: DeviceOpts,
    with: &dyn Compiler,
) -> Loaded {
    let none = Loaded { code: NOTHING, ..Loaded::default() };
    let Some((label, vs, fs)) = gui::GUI.lock().text_of(of) else { return none };
    let Some(fs) = weighted_text(&fs, front) else { return none };
    let name = format!("{label}{}", if front { " front" } else { " accumulation" });
    let t = slots::plain(&vs, &fs, &BTreeMap::new(), device);
    let mut take = |src: &reflect::Source, last| hand(dev, PASS_GUI, id, src, !front, last);
    let code = offer(&t, &name, true, with, &mut take, &mut HostLog);
    Loaded { code: u32::from(code), ..Loaded::default() }
}

/// Interface fragment stage `fs` as a model view's weighted pass over the live chain ([`slots::weighted`]).
pub fn weighted_text(fs: &str, front: bool) -> Option<String> {
    let sizes = chain::sizes();
    with_chain_if_here(false, |c| slots::weighted(fs, front, &sizes, c, &mut HostLog))
}

/// Loads an interface program the shim made the text of: a content pair, or one of its windows'.
pub fn load_interface(
    dev: Option<&impl PassDevice>,
    id: u32,
    label: &str,
    (vs, fs): (&str, &str),
    units: &BTreeMap<String, u32>,
    device: DeviceOpts,
) -> u32 {
    if !may_load(dev) {
        return BAD;
    }
    let t = slots::plain(vs, fs, units, device);
    let mut take = |src: &reflect::Source, last| hand(dev, PASS_GUI, id, src, false, last);
    let code = offer(&t, label, true, &Shaderc, &mut take, &mut HostLog);
    if code == 0 {
        gui::GUI.lock().keep_text(id, vs, fs);
    }
    u32::from(code)
}

/// The shipped text of a slot as Vulkan GLSL, or `hosted`'s; an error in its place says why there is none. Any thread: the
/// interface's regions splice only on the game's.
pub fn text(pass: u8, slot: u32, hosted: Option<Hosted>, device: DeviceOpts) -> Option<GlslProgramOut> {
    let s = find(pass, slot)?;
    let sizes = chain::sizes();
    let mut rung = Rung::default();
    (rung.vs, rung.fs) = if s.made == Made::Interface {
        with_chain_if_here(false, |c| {
            let mut one = |f| slots::interface_text(f, true, &sizes, c, &mut HostLog);
            (one(s.vs), one(s.fs))
        })
    } else {
        slots::shipped(&s, &mut HostLog)
    };
    if let Some(h) = hosted {
        rung.fs = h.fs.into();
    }
    let images = hosted.and_then(|h| h.images).unwrap_or(&[]);
    let t = slots::translate(&s, &rung, images, &sizes, device, &mut HostLog);
    Some(t.unwrap_or_else(|why| GlslProgramOut { error: Some(why), ..Default::default() }))
}

#[cfg(test)]
pub(super) mod tests;
