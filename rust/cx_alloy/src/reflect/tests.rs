//! Reflected programs against a fake device and hand-built SPIR-V: the block is laid out as the module says (and
//! re-laid when an override moves it), writes land where std140 puts them and nowhere else, the bind plan binds by
//! role, own image and stand-in, pipelines are kept per format and blend, and the arena aligns and fills.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::graphics::vk::spirv::{
    DEC_ARRAY_STRIDE, DEC_BINDING, DEC_DESCRIPTOR_SET, DEC_MATRIX_STRIDE, DEC_OFFSET, OP_CONSTANT, OP_DECORATE,
    OP_MEMBER_DECORATE, OP_TYPE_ARRAY, OP_TYPE_FLOAT, OP_TYPE_INT, OP_TYPE_MATRIX, OP_TYPE_POINTER, OP_TYPE_STRUCT,
    OP_TYPE_VECTOR, OP_VARIABLE,
};
use cx_vk::execute::stream::{Cmd, Reader};
use cx_vk::types::Format;

use super::*;
use crate::fake::FakeDevice;

pub(crate) const T_FLOAT: u32 = 1;
pub(crate) const T_INT: u32 = 2;
pub(crate) const T_VEC4: u32 = 3;
const C_TWO: u32 = 5;
const T_ARR2: u32 = 6;
pub(crate) const T_MAT4: u32 = 7;
const T_BLOCK: u32 = 10;

/// A module holding one uniform block at set 0, \`binding\`, of members typed \`types\` at \`offsets\`.
pub(crate) fn module(binding: u32, types: &[u32], offsets: &[u32]) -> Vec<u8> {
    let mut w = vec![0x0723_0203u32, 0x0001_0000, 0, 32, 0];
    let mut op = |op: u32, args: &[u32]| {
        w.push(((args.len() as u32 + 1) << 16) | op);
        w.extend_from_slice(args);
    };
    op(OP_DECORATE, &[20, DEC_DESCRIPTOR_SET, 0]);
    op(OP_DECORATE, &[20, DEC_BINDING, binding]);
    op(OP_DECORATE, &[T_ARR2, DEC_ARRAY_STRIDE, 16]);
    for (i, (&t, &o)) in types.iter().zip(offsets).enumerate() {
        op(OP_MEMBER_DECORATE, &[T_BLOCK, i as u32, DEC_OFFSET, o]);
        if t == T_MAT4 {
            op(OP_MEMBER_DECORATE, &[T_BLOCK, i as u32, DEC_MATRIX_STRIDE, 16]);
        }
    }
    op(OP_TYPE_FLOAT, &[T_FLOAT, 32]);
    op(OP_TYPE_INT, &[T_INT, 32, 1]);
    op(OP_TYPE_VECTOR, &[T_VEC4, T_FLOAT, 4]);
    op(OP_CONSTANT, &[T_INT, C_TWO, 2]);
    op(OP_TYPE_ARRAY, &[T_ARR2, T_FLOAT, C_TWO]);
    op(OP_TYPE_MATRIX, &[T_MAT4, T_VEC4, 4]);
    let mut st = vec![T_BLOCK];
    st.extend_from_slice(types);
    op(OP_TYPE_STRUCT, &st);
    op(OP_TYPE_POINTER, &[11, STORAGE_UNIFORM, T_BLOCK]);
    op(OP_VARIABLE, &[11, 20, STORAGE_UNIFORM]);
    w.iter().flat_map(|x| x.to_le_bytes()).collect()
}

pub(crate) const LOOSE_AT: u32 = VK_UNIFORM_BASE + GLSL_LOOSE_BINDING;
const TYPES: [u32; 5] = [T_FLOAT, T_VEC4, T_ARR2, T_INT, T_MAT4];

/// The embedded text's layout, and an override's that declares the same uniforms in another order.
fn embedded() -> Vec<u8> {
    module(LOOSE_AT, &TYPES, &[0, 16, 32, 64, 80])
}
fn moved() -> Vec<u8> {
    module(LOOSE_AT, &TYPES, &[128, 0, 16, 48, 64])
}
/// A module that keeps no loose block (a vertex stage).
pub(crate) fn bare() -> Vec<u8> {
    module(9, &[T_FLOAT], &[0])
}

/// The translator's declarations, as the shim packs them.
pub(crate) struct Decl {
    names: Vec<u8>,
    loose: Vec<LooseFfi>,
    opaques: Vec<OpaqueFfi>,
}

impl Decl {
    fn span(&mut self, s: &str) -> Span {
        let at = self.names.len() as u32;
        self.names.extend_from_slice(s.as_bytes());
        Span { at, len: s.len() as u32 }
    }
    pub(crate) fn loose(&mut self, ty: &str, name: &str, count: i32) {
        let (name, ty) = (self.span(name), self.span(ty));
        self.loose.push(LooseFfi { name, ty, count });
    }
    pub(crate) fn opaque(&mut self, ty: &str, name: &str, binding: u32, kind: u8) {
        let (name, ty) = (self.span(name), self.span(ty));
        self.opaques.push(OpaqueFfi { name, ty, set: 0, binding, kind, _pad: [0; 3] });
    }
    pub(crate) fn empty() -> Self {
        Decl { names: Vec::new(), loose: Vec::new(), opaques: Vec::new() }
    }
    fn new() -> Self {
        let mut d = Self::empty();
        d.loose("float", "uA", 1);
        d.loose("vec4", "uV", 1);
        d.loose("float", "uArr", 2);
        d.loose("int", "uI", 1);
        d.loose("mat4", "uM", 1);
        d.opaque("sampler2D", "uSrc", 0, BIND_SAMPLED);
        d.opaque("sampler2D", "uContent", 3, BIND_SAMPLED);
        d.opaque("sampler3D", "uVol", 4, BIND_SAMPLED);
        d.opaque("sampler2D", "uOwn", 5, BIND_SAMPLED);
        d.opaque("image2D", "uOut", 1, BIND_STORAGE_IMAGE);
        d
    }
    pub(crate) fn source<'a>(&'a self, vs: &'a [u8], fs: &'a [u8]) -> Source<'a> {
        Source { vs, fs, loose: &self.loose, opaques: &self.opaques, names: &self.names, label: "post test" }
    }
}

fn role_of(name: &str) -> u8 {
    match name {
        "uSrc" => 0,
        "uOwn" => 1,
        _ => NO_ROLE,
    }
}

fn loaded(dev: &FakeDevice, vs: &[u8], fs: &[u8]) -> Reflected {
    let d = Decl::new();
    Reflected::load(dev, &d.source(vs, fs), role_of).unwrap()
}

fn floats(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// Fills the block through \`write\` and answers its bytes, as they were uploaded.
fn filled(r: &mut Reflected, write: impl FnOnce(&mut Block<'_>)) -> Vec<u8> {
    let dev = FakeDevice::new(9);
    let mut a = UniformArena::new();
    a.ensure(&dev, "arena", true).unwrap();
    let mut e = Encoder::new();
    r.fill(&mut e, &mut a, write).unwrap().unwrap();
    let mut out = Vec::new();
    each(&e, |c| {
        if let Cmd::UpdateBuffer { bytes, .. } = c {
            out = bytes.to_vec();
        }
    });
    out
}

fn each(e: &Encoder, mut f: impl FnMut(Cmd<'_>)) {
    let b = e.bytes().unwrap();
    let mut w = vec![0u64; b.len() / 8];
    bytemuck::cast_slice_mut::<u64, u8>(&mut w).copy_from_slice(b);
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    while let Some(c) = r.next().unwrap() {
        f(c);
    }
}

#[test]
fn the_block_is_laid_out_as_the_module_says() {
    let dev = FakeDevice::new(1);
    let r = loaded(&dev, &bare(), &embedded());
    assert_eq!(r.block_bytes(), 144);
    assert_eq!(r.loc("uA").desc, LooseMemberDesc { offset: 0, bytes: 4, stride: 0, ints: 0 });
    assert_eq!(r.loc("uArr").desc, LooseMemberDesc { offset: 32, bytes: 32, stride: 16, ints: 0 });
    assert_eq!(r.loc("uI").desc, LooseMemberDesc { offset: 64, bytes: 4, stride: 0, ints: 1 });
    assert_eq!(r.loc("uM").desc, LooseMemberDesc { offset: 80, bytes: 64, stride: 0, ints: 0 });
    assert_eq!(r.loc("uMissing"), Loc::NONE);
    assert_eq!(dev.live("shader"), 2);
}

#[test]
fn the_vertex_module_is_read_when_the_fragment_keeps_no_block() {
    let dev = FakeDevice::new(1);
    let r = loaded(&dev, &embedded(), &bare());
    assert_eq!(r.loc("uV").desc.offset, 16);
}

#[test]
fn an_override_that_moves_the_block_moves_every_write() {
    let dev = FakeDevice::new(1);
    let mut r = loaded(&dev, &bare(), &moved());
    let (a, v) = (r.loc("uA"), r.loc("uV"));
    let b = filled(&mut r, |b| {
        b.f32(a, 7.0);
        b.vec4(v, [1.0, 2.0, 3.0, 4.0]);
    });
    let f = floats(&b);
    assert_eq!(f[32], 7.0, "uA lands at 128, where the override's module put it");
    assert_eq!(&f[0..4], &[1.0, 2.0, 3.0, 4.0]);
}

#[test]
fn a_block_whose_members_do_not_match_is_not_written() {
    let dev = FakeDevice::new(1);
    let mut d = Decl::new();
    d.loose("float", "uExtra", 1);
    let mut r = Reflected::load(&dev, &d.source(&bare(), &embedded()), role_of).unwrap();
    assert_eq!(r.block_bytes(), 0);
    assert_eq!(r.loc("uA"), Loc::NONE);
    let mut a = UniformArena::new();
    let mut e = Encoder::new();
    assert_eq!(r.fill(&mut e, &mut a, |_| panic!("no block to fill")), Ok(None));
}

#[test]
fn writes_land_at_std140_offsets_and_nowhere_else() {
    let dev = FakeDevice::new(1);
    let mut r = loaded(&dev, &bare(), &embedded());
    let (arr, i, m, none) = (r.loc("uArr"), r.loc("uI"), r.loc("uM"), r.loc("uMissing"));
    let mut mat = [0.0f32; 16];
    for (k, x) in mat.iter_mut().enumerate() {
        *x = k as f32;
    }
    let b = filled(&mut r, |b| {
        b.each_f32(arr, &[5.0, 6.0]);
        b.i32(i, 9);
        b.mat4(m, &mat);
        b.f32(none, 1.0);
        b.each_f32(arr, &[1.0, 2.0, 3.0]);
    });
    let f = floats(&b);
    assert_eq!((f[8], f[12]), (1.0, 2.0), "array elements at their 16-byte stride");
    assert_eq!(f[9], 0.0, "nothing in the padding");
    assert_eq!(i32::from_le_bytes(b[64..68].try_into().unwrap()), 9);
    assert_eq!(&f[20..36], &mat);
    assert_eq!(r.stats().dropped, 1, "the third element is counted, the missing name is not");
    assert_eq!(r.stats().mismatched, 0);
}

#[test]
fn a_write_of_the_other_kind_is_converted_and_counted() {
    let dev = FakeDevice::new(1);
    let mut r = loaded(&dev, &bare(), &embedded());
    let (a, i) = (r.loc("uA"), r.loc("uI"));
    let b = filled(&mut r, |b| {
        b.i32(a, 3);
        b.f32(i, 2.75);
    });
    assert_eq!(floats(&b)[0], 3.0);
    assert_eq!(i32::from_le_bytes(b[64..68].try_into().unwrap()), 2);
    assert_eq!(r.stats().mismatched, 2);
}

/// A block written lane by lane, as words: a `float` at 0, a `vec2` at 16, a `vec3` at 32, a `vec4` at 48 and a `vec3[2]`
/// at 64, 96 bytes, so every member but the `vec4` has padding after it.
fn lanes() -> Loose {
    let field = |at: u32, len: u32, offset: i32, bytes: i32, stride: i32| LooseField {
        name: Span { at, len },
        offset,
        bytes,
        stride,
        ints: 0,
    };
    let fields = [field(0, 2, 0, 4, 0), field(2, 2, 16, 8, 0), field(4, 2, 32, 12, 0), field(6, 2, 48, 16, 0), field(8, 2, 64, 32, 16)];
    Loose::of_shim("lanes", "u1u2u3u4uA", &fields, 96).unwrap()
}

#[test]
fn a_vector_write_stays_out_of_the_padding() {
    let mut l = lanes();
    let (x, y, z, w, each) = (l.loc("u1"), l.loc("u2"), l.loc("u3"), l.loc("u4"), l.loc("uA"));
    let one = |l: &mut Loose, write: &dyn Fn(&mut Block<'_>)| floats(l.write(|b| write(b)));
    let mut want = [0.0f32; 24];
    want[0] = 1.5;
    assert_eq!(one(&mut l, &|b| b.f32(x, 1.5)), want);
    want = [0.0; 24];
    want[4..6].copy_from_slice(&[2.5, 3.5]);
    assert_eq!(one(&mut l, &|b| b.vec2(y, [2.5, 3.5])), want);
    want = [0.0; 24];
    want[8..11].copy_from_slice(&[4.5, 5.5, 6.5]);
    assert_eq!(one(&mut l, &|b| b.vec3(z, [4.5, 5.5, 6.5])), want);
    want = [0.0; 24];
    want[12..16].copy_from_slice(&[7.5, 8.5, 9.5, 10.5]);
    assert_eq!(one(&mut l, &|b| b.vec4(w, [7.5, 8.5, 9.5, 10.5])), want);
    want = [0.0; 24];
    want[16..19].copy_from_slice(&[11.5, 12.5, 13.5]);
    assert_eq!(one(&mut l, &|b| b.vec3(each, [11.5, 12.5, 13.5])), want);
}

#[test]
fn every_lane_written_as_the_other_kind_is_converted() {
    let mut l = lanes();
    let (y, z, w) = (l.loc("u2"), l.loc("u3"), l.loc("u4"));
    let got = floats(l.write(|b| {
        b.ivec2(y, [1781, 965]);
        b.ivec3(z, [1, -2, 3]);
        b.ivec4(w, [4, 5, -6, 7]);
    }));
    let mut want = [0.0f32; 24];
    want[4..6].copy_from_slice(&[1781.0, 965.0]);
    want[8..11].copy_from_slice(&[1.0, -2.0, 3.0]);
    want[12..16].copy_from_slice(&[4.0, 5.0, -6.0, 7.0]);
    assert_eq!(got, want);

    let ints = [LooseField { name: Span { at: 0, len: 2 }, offset: 0, bytes: 8, stride: 0, ints: 1 }];
    let mut l = Loose::of_shim("ints", "uI", &ints, 16).unwrap();
    let i = l.loc("uI");
    let b = l.write(|b| b.vec2(i, [1781.75, -965.25])).to_vec();
    let got: Vec<i32> = b.chunks_exact(4).map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    assert_eq!(got, [1781, -965, 0, 0]);
}

#[test]
fn a_stale_loc_never_writes_past_the_block() {
    let dev = FakeDevice::new(1);
    let mut d = Decl { names: Vec::new(), loose: Vec::new(), opaques: Vec::new() };
    d.loose("float", "uA", 1);
    let small = module(LOOSE_AT, &[T_FLOAT], &[0]);
    let mut r = Reflected::load(&dev, &d.source(&bare(), &small), role_of).unwrap();
    let wide = loaded(&dev, &bare(), &embedded()).loc("uM");
    let b = filled(&mut r, |b| b.mat4(wide, &[1.0; 16]));
    assert_eq!(b, vec![0u8; 16]);
    assert_eq!(r.stats().dropped, 1);
}

#[test]
fn refused_inputs_make_nothing() {
    let dev = FakeDevice::new(1);
    let d = Decl::new();
    assert_eq!(Reflected::load(&dev, &d.source(&[], &embedded()), role_of).err(), Some(Refusal::BadArg));
    assert_eq!(Reflected::load(&dev, &d.source(&bare(), &[1, 2, 3]), role_of).err(), Some(Refusal::BadArg));
    let mut bad = Decl::new();
    bad.loose[0].name = Span { at: 1000, len: 2 };
    assert_eq!(Reflected::load(&dev, &bad.source(&bare(), &embedded()), role_of).err(), Some(Refusal::BadArg));
    dev.refuse("post test", Refusal::NoRoom);
    assert_eq!(Reflected::load(&dev, &d.source(&bare(), &embedded()), role_of).err(), Some(Refusal::NoRoom));
    assert_eq!(dev.live("shader"), 0);
}

#[test]
fn a_slot_wants_its_program_until_the_last_text_is_refused() {
    let dev = FakeDevice::new(1);
    let d = Decl::new();
    let mut s = Slot::Wanted;
    assert_ne!(s.load(&dev, &d.source(&[], &[]), role_of, false), 0);
    assert!(s.is_wanted(), "the embedded text is asked for next");
    assert_ne!(s.load(&dev, &d.source(&[], &[]), role_of, true), 0);
    assert!(matches!(s, Slot::Refused));
    assert_eq!(s.load(&dev, &d.source(&bare(), &embedded()), role_of, true), 0);
    assert!(s.get().is_some());
    s.get().unwrap().pipe(&dev, Format::Rgba16F as u8, Blend::None).unwrap();
    s.drop_on(&dev);
    assert!(s.is_wanted());
    assert_eq!(dev.live("shader") + dev.live("pipeline"), 0);
}

#[test]
fn pipelines_are_kept_per_format_and_blend() {
    let dev = FakeDevice::new(1);
    let mut r = loaded(&dev, &bare(), &embedded());
    let f = Format::Rgba16F as u8;
    let p = r.pipe(&dev, f, Blend::Add).unwrap();
    assert_eq!(r.pipe(&dev, f, Blend::Add), Ok(p));
    let add = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((add.blend[0].enable, add.blend[0].src_rgb, add.blend[0].dst_rgb), (1, 1, 1));
    r.pipe(&dev, f, Blend::Fog).unwrap();
    let fog = dev.s.borrow().last_pipe.unwrap().blend[0];
    assert_eq!((fog.src_rgb, fog.dst_rgb, fog.src_a, fog.dst_a), (1, 2, 0, 1));
    for b in [Blend::None, Blend::Over, Blend::Add] {
        r.pipe(&dev, Format::Rgba8 as u8, b).unwrap();
    }
    assert_eq!(dev.live("pipeline"), PIPES, "a full cache replaces one");
    dev.refuse("post test", Refusal::BadArg);
    assert_eq!(r.pipe(&dev, Format::R8 as u8, Blend::None), Err(Skip::NoPipeline));
    assert_eq!(r.pipe(&dev, Format::R8 as u8, Blend::None), Err(Skip::NoPipeline), "not asked again");
    for why in [Refusal::NotYet, Refusal::Later] {
        dev.s.borrow_mut().refuse.clear();
        dev.refuse("post test", why);
        assert_eq!(r.pipe(&dev, Format::Rg16F as u8, Blend::None), Err(Skip::NotYet), "{why:?}");
    }
    dev.s.borrow_mut().refuse.clear();
    assert!(r.pipe(&dev, Format::Rg16F as u8, Blend::None).is_ok(), "one the device tries again is");
    assert_eq!(r.pipe(&dev, Format::R8 as u8, Blend::None), Err(Skip::NoPipeline), "what stands does");
    r.destroy(&dev);
    assert_eq!(dev.live("shader") + dev.live("pipeline"), 0);
}

#[test]
fn a_draw_binds_by_role_own_image_and_stand_in() {
    let dev = FakeDevice::new(1);
    let mut r = loaded(&dev, &bare(), &embedded());
    let (lin, near) = (SamplerId(70), SamplerId(71));
    let roles = [(ImageId(100), lin), (ImageId(101), near)];
    let own = [ImageBinding { slot: 5, image: ImageId(200), sampler: near, mip: 0 }];
    let sto = [
        ImageBinding { slot: 1, image: ImageId(300), ..ImageBinding::default() },
        ImageBinding { slot: 2, image: ImageId(301), ..ImageBinding::default() },
    ];
    let t = Inputs {
        roles: &roles,
        stand_in: [ImageId(50), ImageId(51)],
        fallback: lin,
        own: &own,
        storage_images: &sto,
        ..Inputs::default()
    };
    let block = BufferBinding { slot: LOOSE_SLOT, buffer: BufferId(9), offset: 256, bytes: 144 };
    let mut e = Encoder::new();
    let rect = Rect { x: 0, y: 0, w: 64, h: 32 };
    assert_eq!(r.draw(&dev, &mut e, ImageId(1), Format::Rgba16F as u8, Blend::None, LoadOp::DontCare, rect, Some(block), &t), Ok(1));
    let mut seen = 0;
    each(&e, |c| {
        if let Cmd::BindSet { uniforms, sampled, storage_images, .. } = c {
            seen += 1;
            assert_eq!(uniforms, &[block]);
            let got: Vec<(u32, u32, u32)> = sampled.iter().map(|b| (b.slot, b.image.0, b.sampler.0)).collect();
            assert_eq!(got, vec![(0, 100, 70), (3, 50, 70), (4, 51, 70), (5, 200, 71)]);
            assert_eq!(storage_images, &sto[..1], "only the declared storage image");
        }
        if let Cmd::SetViewport(v) = c {
            assert_eq!(v, rect);
        }
    });
    assert_eq!(seen, 1);
}

#[test]
fn a_draw_beside_writes_both_targets_under_their_blends() {
    let dev = FakeDevice::new(1);
    let mut r = loaded(&dev, &bare(), &embedded());
    let (hdr, react) = (Format::Rgba16F as u8, Format::R8 as u8);
    let one = r.pipe(&dev, hdr, Blend::Reveal).unwrap();
    let side = Beside { image: ImageId(2), fmt: react, blend: Blend::Cover };
    let t = Inputs { beside: Some(side), ..Inputs::default() };
    let mut e = Encoder::new();
    let rect = Rect { x: 0, y: 0, w: 8, h: 8 };
    assert_eq!(r.draw(&dev, &mut e, ImageId(1), hdr, Blend::Reveal, LoadOp::Load, rect, None, &t), Ok(1));
    let d = dev.s.borrow().last_pipe.unwrap();
    assert_eq!((d.targets.color_count, d.targets.colors[0], d.targets.colors[1]), (2, hdr, react));
    let (rv, cv) = (d.blend[0], d.blend[1]);
    assert_eq!((rv.src_rgb, rv.dst_rgb, rv.src_a, rv.dst_a), (3, 2, 3, 2), "the revealage weighs the target");
    assert_eq!((cv.src_rgb, cv.dst_rgb, cv.src_a, cv.dst_a), (1, 5, 1, 5), "coverage over coverage");
    assert_eq!(dev.live("pipeline"), 2, "the pair is its own pipeline beside the single target's");
    assert_eq!(r.pipe(&dev, hdr, Blend::Reveal), Ok(one), "the single target's is kept");
    let mut begun = 0;
    each(&e, |c| {
        if let Cmd::BeginRenderPass { colors, .. } = c {
            begun += 1;
            let got: Vec<(u32, u8)> = colors.iter().map(|a| (a.image.0, a.load)).collect();
            assert_eq!(got, vec![(1, LoadOp::Load as u8), (2, LoadOp::Load as u8)]);
        }
    });
    assert_eq!(begun, 1);
}

#[test]
fn a_program_that_reads_the_engine_block_draws_only_with_it() {
    let dev = FakeDevice::new(1);
    let mut d = Decl::new();
    d.opaque("", "CxEngine", ENGINE_SLOT, BIND_UNIFORM_BLOCK);
    let mut r = Reflected::load(&dev, &d.source(&bare(), &embedded()), role_of).unwrap();
    assert!(r.reads_engine());
    let mut e = Encoder::new();
    let f = Format::Rgba16F as u8;
    let rect = Rect { x: 0, y: 0, w: 8, h: 8 };
    let mut t = Inputs::default();
    assert_eq!(r.draw(&dev, &mut e, ImageId(1), f, Blend::None, LoadOp::Load, rect, None, &t), Err(Skip::NoEngine));
    let eng = BufferBinding { slot: ENGINE_SLOT, buffer: BufferId(4), offset: 0, bytes: 64 };
    t.engine = Some(eng);
    assert_eq!(r.draw(&dev, &mut e, ImageId(1), f, Blend::None, LoadOp::Load, rect, None, &t), Ok(1));
}

#[test]
fn the_arena_aligns_fills_and_starts_over_each_frame() {
    let dev = FakeDevice::new(1);
    let mut a = UniformArena::new();
    let mut e = Encoder::new();
    assert_eq!(a.put(&mut e, LOOSE_SLOT, &[0; 16]), None, "not made yet");
    a.ensure(&dev, "arena", true).unwrap();
    a.begin(1);
    let first = a.put(&mut e, LOOSE_SLOT, &[0; 48]).unwrap();
    let second = a.put(&mut e, LOOSE_SLOT, &[0; 16]).unwrap();
    assert_eq!((first.offset, second.offset, second.bytes), (0, 256, 16));
    let n = (ARENA_BYTES / ARENA_ALIGN) as usize - 2;
    for _ in 0..n {
        assert!(a.put(&mut e, LOOSE_SLOT, &[0; 16]).is_some());
    }
    assert_eq!(a.put(&mut e, LOOSE_SLOT, &[0; 16]), None, "full");
    a.begin(1);
    assert_eq!(a.put(&mut e, LOOSE_SLOT, &[0; 16]), None, "the same frame stays full");
    a.begin(2);
    assert_eq!(a.put(&mut e, LOOSE_SLOT, &[0; 16]).unwrap().offset, 0);
    a.destroy(&dev);
    assert_eq!(dev.live("buffer"), 0);
}

#[test]
fn a_block_may_end_at_the_arenas_end_and_not_one_byte_past() {
    let dev = FakeDevice::new(1);
    let mut e = Encoder::new();
    let mut a = UniformArena::new();
    a.ensure(&dev, "arena", true).unwrap();
    // the buffer's 32 KiB written as a number
    a.used = 32768 - 256;
    assert_eq!(a.put(&mut e, LOOSE_SLOT, &[0; 257]), None);
    assert_eq!(a.put(&mut e, LOOSE_SLOT, &[0; 256]).map(|b| b.offset + b.bytes), Some(32768));
}

#[test]
fn twenty_content_samplers_are_all_bound() {
    let dev = FakeDevice::new(1);
    let mut d = Decl::empty();
    for i in 0..20u32 {
        d.opaque("sampler2D", &format!("uContent{i}"), i, BIND_SAMPLED);
    }
    let r = Reflected::load(&dev, &d.source(&bare(), &bare()), role_of).unwrap();
    let slots: Vec<u32> = r.sampled().map(|(b, _, _)| b).collect();
    assert_eq!((slots.len(), slots.last()), (20, Some(&19)));
}

#[test]
fn load_with_sees_bindings_lists_storage_and_writes_a_bare_block() {
    let dev = FakeDevice::new(1);
    let mut d = Decl::new();
    d.opaque("buffer", "GuiRecs", 4, BIND_STORAGE_BLOCK);
    let by_binding = |name: &str, binding: u32| if name == "uOwn" { binding as u8 } else { NO_ROLE };
    let mut r = Reflected::load_with(&dev, &d.source(&bare(), &embedded()), by_binding).unwrap();
    let roles: Vec<(u32, u8)> = r.sampled().map(|(b, role, _)| (b, role)).collect();
    assert!(roles.contains(&(5, 5)) && roles.contains(&(0, NO_ROLE)));
    assert!(r.declares_storage(4) && !r.declares_storage(3));
    let (a, i) = (r.loc("uA"), r.loc("uI"));
    let bytes = r.write_block(|b| {
        b.f32(a, 2.0);
        b.i32(i, 7);
    });
    assert_eq!(bytes.len(), 144);
    assert_eq!(floats(bytes)[0], 2.0);
    assert_eq!(i32::from_le_bytes([bytes[64], bytes[65], bytes[66], bytes[67]]), 7);
    let again = r.write_block(|_| {}).to_vec();
    assert!(again.iter().all(|&b| b == 0), "each write starts from zero");
}

#[test]
fn a_tables_program_lays_its_block_out_as_a_handed_over_one() {
    let declared = |ty: &str, name: &str, array: &str| GlslLooseOut { ty: ty.into(), name: name.into(), array: array.into() };
    let loose = [declared("mat4", "uVP", ""), declared("uvec2", "uAt", ""), declared("vec4", "uPlanes", "[2]")];
    let at = [(0, 64), (64, 8), (80, 32)].map(|(offset, size)| MemberLayout { offset, size });
    let mut of = Loose::of("a table's", &loose, &at, 112).unwrap();
    let fields = [
        LooseField { name: Span { at: 0, len: 3 }, offset: 0, bytes: 64, stride: 0, ints: 0 },
        LooseField { name: Span { at: 3, len: 3 }, offset: 64, bytes: 8, stride: 0, ints: 1 },
        LooseField { name: Span { at: 6, len: 7 }, offset: 80, bytes: 32, stride: 16, ints: 0 },
    ];
    let mut shim = Loose::of_shim("a shim's", "uVPuAtuPlanes", &fields, 112).unwrap();
    assert!(of.members().eq(shim.members()));
    assert_eq!(of.bytes(), shim.bytes());
    for name in ["uVP", "uAt", "uPlanes", "uNone"] {
        assert_eq!(of.loc(name), shim.loc(name));
    }
    let fill = |l: &mut Loose| {
        let (a, p) = (l.loc("uAt"), l.loc("uPlanes"));
        l.write(|b| {
            b.ivec2(a, [7, 9]);
            b.each_vec4(p, &[[1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0]]);
        })
        .to_vec()
    };
    assert_eq!(fill(&mut of), fill(&mut shim));
    // a program whose modules keep no block has no members, whatever its text declares
    let none = Loose::of("none", &loose, &[], 0).unwrap();
    assert_eq!((none.members().count(), none.bytes()), (0, 0));
}
