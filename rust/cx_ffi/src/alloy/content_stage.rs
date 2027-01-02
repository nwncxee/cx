//! The C ABI of a content stage's translation (`cx_core::alloy::shader::content`) over a reader the caller gives: the
//! interface's twins of a pair and the self-checks. A pair the world draws is read, translated and built in Rust.

use alloc::string::String;
use alloc::vec::Vec;

use cx_alloy::programs::source::{HostLog, Reply};
use cx_core::alloy::core::types::{BuildVersion, CX_DEF_AO, CX_DEF_SELFILLUM};
use cx_core::alloy::shader::content::{Half, Kind, Param, Stage, translate};

use super::pass::{bytes_in, out_ok};
use super::shader::{AskFn, Text, text_in};
use crate::graphics::vk_glsl::{P16GlslBuf, push_str, read_str, read_u32_le, vec_to_buf};

/// [`TranslateIn::flags`]: the fragment half.
pub const IN_FRAGMENT: u32 = 1;
/// [`TranslateIn::flags`]: a sky's.
pub const IN_SKY: u32 = 2;
/// [`TranslateIn::flags`]: the vertex half of a skinned model preview.
pub const IN_MODEL_VIEW: u32 = 4;
/// [`TranslateIn::flags`]: there is a vertex half in [`TranslateIn::vertex`].
pub const IN_VERTEX: u32 = 8;

/// A stage to translate (`Stage`).
#[repr(C)]
pub struct TranslateIn {
    pub resref: Text,
    pub env: Text,
    pub defs: Text,
    pub ahead: Text,
    pub partner: Text,
    /// Its vertex half's lanes and varyings, packed as [`cxrs_shd_translate`] packs them.
    pub vertex: Text,
    pub version: i32,
    pub revision: i32,
    /// `IN_*`.
    pub flags: u32,
}

fn push_u32(out: &mut Vec<u8>, n: u32) {
    out.extend_from_slice(&n.to_le_bytes());
}

fn push_all(out: &mut Vec<u8>, all: &[String]) {
    push_u32(out, all.len() as u32);
    all.iter().for_each(|s| push_str(out, s));
}

/// `params` as the shim reads them: a count, then each one's name, kind and lane.
pub(super) fn push_params(out: &mut Vec<u8>, params: &[Param]) {
    push_u32(out, params.len() as u32);
    for p in params {
        push_str(out, &p.name);
        push_u32(out, p.kind as u32);
        push_u32(out, p.lane);
    }
}

/// A half's facts by bit, in the order of the shim's `ContentStage.Result`.
fn facts(h: &Half) -> u32 {
    let bits = [
        h.refused.is_some(),
        h.cuts,
        h.reads_plt,
        h.reads_lights,
        h.post,
        h.alpha_post,
        h.unlit_post,
        h.sets_alpha,
        h.writes_depth,
        h.caps & CX_DEF_SELFILLUM != 0,
        h.no_keyhole,
        h.caps & CX_DEF_AO != 0,
        h.kinds() & 1 != 0,
        // (not its ambient occlusion: the decal layer has no room for one, and the surface under the decal has its own)
        h.caps & !CX_DEF_AO != 0,
        h.kinds() & 2 != 0,
        h.kinds() & 4 != 0,
    ];
    bits.iter().enumerate().fold(0, |all, (at, &on)| all | u32::from(on) << at)
}

/// `h` as the shim reads it.
pub(super) fn pack(h: &Half) -> Vec<u8> {
    let mut out = Vec::with_capacity(h.host.len() + 256);
    push_params(&mut out, &h.params);
    push_all(&mut out, &h.outputs);
    push_u32(&mut out, facts(h));
    push_str(&mut out, h.refused.as_deref().unwrap_or(""));
    push_str(&mut out, &h.host);
    push_all(&mut out, &h.notes);
    out
}

/// The lanes and varyings [`pack`] opens with.
fn unpack(raw: &[u8]) -> Option<Half> {
    let (mut h, mut at) = (Half::default(), 0);
    for _ in 0..read_u32_le(raw, &mut at)? {
        let name = read_str(raw, &mut at)?.into();
        let kind = Kind::of(u8::try_from(read_u32_le(raw, &mut at)?).ok()?)?;
        h.params.push(Param { name, kind, lane: read_u32_le(raw, &mut at)? });
    }
    for _ in 0..read_u32_le(raw, &mut at)? {
        h.outputs.push(read_str(raw, &mut at)?.into());
    }
    Some(h)
}

/// Stage `args`, whose text and includes `ask` reads, translated and packed into `*out`: its lanes and the varyings of its
/// own, its facts by bit, why it is refused, the region's text and the notes for the log. 1; 0 with nothing written for a
/// bad argument. **Thread:** any; `ask` runs on the caller's, inside the call.
///
/// # Safety
/// `args` readable and every text in it valid for its length; `ask` takes `ctx` and answers as [`AskFn`] says; `out`
/// writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_shd_translate(
    args: *const TranslateIn,
    ask: Option<AskFn>,
    ctx: usize,
    out: *mut P16GlslBuf,
) -> u8 {
    if !out_ok(out) || !out_ok(args.cast_mut()) {
        return 0;
    }
    unsafe { out.write(P16GlslBuf::default()) };
    let a = unsafe { &*args };
    let texts = [a.resref, a.env, a.defs, a.ahead, a.partner].map(|t| unsafe { text_in(t.ptr, t.len) });
    let ([Some(resref), Some(env), Some(defs), Some(ahead), Some(partner)], Some(ask)) = (texts, ask) else { return 0 };
    let on = |bit| a.flags & bit != 0;
    let vertex = if on(IN_VERTEX) {
        let Some(v) = unsafe { bytes_in(a.vertex.ptr, a.vertex.len) }.and_then(unpack) else { return 0 };
        Some(v)
    } else {
        None
    };
    let stage = Stage {
        resref,
        fragment: on(IN_FRAGMENT),
        env,
        defs,
        ahead,
        build: BuildVersion { version: a.version, revision: a.revision },
        vertex: vertex.as_ref(),
        partner,
        sky: on(IN_SKY),
        model_view: on(IN_MODEL_VIEW),
    };
    let mut read = |name: &str| {
        let mut reply = Reply::default();
        // SAFETY: the caller vouches for `ask`; `reply` outlives the call and nothing else touches it meanwhile
        unsafe { ask(ctx, name.as_ptr(), name.len(), &raw mut reply) };
        String::from_utf8(reply.0?).ok()
    };
    let half = translate(&stage, &mut read, &mut HostLog);
    unsafe { out.write(vec_to_buf(pack(&half))) };
    1
}

#[cfg(test)]
mod tests {
    use super::super::shader::cxrs_shd_reply;
    use super::*;
    use crate::graphics::vk_glsl::cxrs_p16_glsl_buf_free;

    const NONE: Text = Text { ptr: core::ptr::null(), len: 0 };

    fn text(s: &[u8]) -> Text {
        Text { ptr: s.as_ptr(), len: s.len() }
    }

    unsafe extern "C" fn stage(ctx: usize, name: *const u8, len: usize, reply: *mut Reply) {
        assert_eq!(ctx, 3);
        let body: &[u8] = b"uniform float fA;\nin vec3 vB;\nvoid main() { }\n";
        if unsafe { text_in(name, len) } == Some("cx_x") {
            assert_eq!(unsafe { cxrs_shd_reply(reply, body.as_ptr(), body.len()) }, 1);
        }
    }

    fn blank() -> TranslateIn {
        TranslateIn {
            resref: text(b"cx_x"),
            env: NONE,
            defs: NONE,
            ahead: NONE,
            partner: NONE,
            vertex: NONE,
            version: 1,
            revision: 2,
            flags: IN_FRAGMENT | IN_SKY | IN_VERTEX,
        }
    }

    #[test]
    fn a_half_crosses_with_its_vertex_halfs_lanes() {
        let given = Half {
            params: [Param { name: "fA".into(), kind: Kind::Float, lane: 0 }].into(),
            outputs: ["vB".into()].into(),
            ..Half::default()
        };
        let packed = pack(&given);
        let mut out = P16GlslBuf::default();
        let args = TranslateIn { vertex: text(&packed), ..blank() };
        assert_eq!(unsafe { cxrs_shd_translate(&args, Some(stage), 3, &mut out) }, 1);
        let raw = unsafe { bytes_in(out.ptr, out.len) }.unwrap().to_vec();
        unsafe { cxrs_p16_glsl_buf_free(out.ptr, out.len, out.cap) };
        assert_eq!(unpack(&raw).unwrap().params, given.params);
        let all = String::from_utf8_lossy(&raw);
        assert!(all.contains("#define BUILD_REVISION 2\n") && all.contains("in vec3 vB;"), "{all}");
    }

    #[test]
    fn bad_arguments_are_refused() {
        let mut out = P16GlslBuf::default();
        let bad = Text { ptr: core::ptr::null(), len: 1 };
        unsafe {
            assert_eq!(cxrs_shd_translate(core::ptr::null(), Some(stage), 3, &mut out), 0);
            assert_eq!(cxrs_shd_translate(&blank(), Some(stage), 3, core::ptr::null_mut()), 0);
            // no vertex half where the flag promises one
            assert_eq!(cxrs_shd_translate(&blank(), Some(stage), 3, &mut out), 0);
            let args = TranslateIn { flags: 0, ..blank() };
            assert_eq!(cxrs_shd_translate(&args, None, 3, &mut out), 0);
            assert_eq!(cxrs_shd_translate(&TranslateIn { env: bad, ..args }, Some(stage), 3, &mut out), 0);
        }
        assert!(out.ptr.is_null());
    }
}
