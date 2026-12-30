//! The GUI pass against a fake device: a screen layer's draws go in one pass with the state bound once, a draw the
//! seam has no twin for is counted and not drawn, a released view takes nothing, a model view whose translucent draws
//! want it is solved over black and white, and CX's windows and the theme reveal record as the C# did.

use alloc::vec;
use alloc::vec::Vec;

use cx_core::graphics::vk::glsl::types::BIND_SAMPLED;
use cx_vk::error::Refusal;
use cx_vk::execute::stream::{Cmd, Reader};

use super::*;
use crate::fake::FakeDevice;
use crate::reflect::tests::{Decl, LOOSE_AT, T_INT, T_VEC4, bare, module};
use crate::{TEST_SERIAL, status};

const SCREEN: ImageId = ImageId(900);
const DEPTH: ImageId = ImageId(901);
const STAND_IN: ImageId = ImageId(902);
const MAP_STAND_IN: ImageId = ImageId(903);
const TEX: ImageId = ImageId(904);
const SNAP: ImageId = ImageId(905);
const LOOSE: BufferId = BufferId(800);
const VTX: BufferId = BufferId(801);
const IDX: BufferId = BufferId(802);
const LAYOUT: VertexLayoutId = VertexLayoutId(7);
const LIN: SamplerId = SamplerId(5);
const NEAR: SamplerId = SamplerId(6);
const GL_TRIANGLES: u32 = 4;
const GL_SRC_ALPHA: u32 = 0x302;
const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x303;

fn frame() -> GuiFrame {
    GuiFrame {
        screen: SCREEN,
        depth: DEPTH,
        w: 640,
        h: 480,
        loose: LOOSE,
        loose_cap: 1 << 16,
        uniform_align: 256,
        stand_in: STAND_IN,
        map_stand_in: MAP_STAND_IN,
        stand_in_cube: ImageId(906),
        linear: LIN,
        nearest: NEAR,
        screen_fmt: Format::Rgba8 as u8,
        ..GuiFrame::default()
    }
}

/// A program of two int terms (`a`, `b`) and the samplers `names`, from binding 0.
fn load(s: &mut GuiState, dev: &FakeDevice, id: u32, a: &str, b: &str, names: &[&str]) -> u8 {
    let mut d = Decl::empty();
    d.loose("int", a, 1);
    d.loose("int", b, 1);
    for (i, n) in names.iter().enumerate() {
        d.opaque("sampler2D", n, i as u32, BIND_SAMPLED);
    }
    let fs = module(LOOSE_AT, &[T_INT, T_INT], &[0, 16]);
    s.load(dev, id, &d.source(&bare(), &fs), false, true)
}

/// A program of two vec4 terms (the theme reveal's wave and glow) and one sampler.
fn load_vec(s: &mut GuiState, dev: &FakeDevice, id: u32, a: &str, b: &str, sampler: &str) -> u8 {
    let mut d = Decl::empty();
    d.loose("vec4", a, 1);
    d.loose("vec4", b, 1);
    d.opaque("sampler2D", sampler, 0, BIND_SAMPLED);
    let fs = module(LOOSE_AT, &[T_VEC4, T_VEC4], &[0, 16]);
    s.load(dev, id, &d.source(&bare(), &fs), false, true)
}

fn begun(dev: &FakeDevice, views: &[GuiView]) -> GuiState {
    let mut s = GuiState::fresh(0);
    assert_eq!(load(&mut s, dev, PROG_GUI, "uBoneStart", "uGamma", &["uTex"]), 0);
    assert_eq!(s.begin(dev, &frame(), views, &EngineTerms::zeroed()), status::READY);
    s
}

fn layer(target: u32, view: i32, first: i32, count: i32) -> GuiLayer {
    GuiLayer { w: 640, h: 480, sw: 640, sh: 480, far: 1.0, first, count, target, view, ..GuiLayer::default() }
}

fn draw(tex: i32) -> GuiDraw {
    GuiDraw {
        layout: LAYOUT,
        vtx: VTX,
        idx: IDX,
        prog: NO_PROG,
        front: NO_PROG,
        accum: NO_PROG,
        count: 6,
        con_at: -1,
        tex_name: tex,
        maps_at: -1,
        prim: GL_TRIANGLES,
        src: GL_SRC_ALPHA,
        dst: GL_ONE_MINUS_SRC_ALPHA,
        flags: D_INDEXED | D_BLEND,
        discard: -1.0,
        tex: GuiBind { image: TEX, sampler: LIN },
        ..GuiDraw::default()
    }
}

#[derive(Debug, PartialEq)]
enum Seen {
    Read(Vec<ImageId>),
    Viewport(Rect),
    Scissor(Rect),
    Pipe,
    Bind(usize, Vec<(ImageId, SamplerId)>),
    Pass(Vec<(ImageId, u8)>, Option<(ImageId, u8)>),
    Block,
    Draw,
    End,
}

fn seen(o: &GuiOut) -> Vec<Seen> {
    assert_eq!(o.status, status::RECORDED);
    let mut w = vec![0u64; o.bytes as usize / 8];
    assert!(encoded::take(bytemuck::cast_slice_mut(&mut w)));
    let mut r = Reader::new(bytemuck::cast_slice(&w)).unwrap();
    let mut v = Vec::new();
    while let Some(c) = r.next().unwrap() {
        v.push(match c {
            Cmd::ReadImages { images, .. } => Seen::Read(images.to_vec()),
            Cmd::SetViewport(r) => Seen::Viewport(r),
            Cmd::SetScissor(r) => Seen::Scissor(r),
            Cmd::SetPipeline(_) => Seen::Pipe,
            Cmd::BindSet { uniforms, sampled, .. } => {
                Seen::Bind(uniforms.len(), sampled.iter().map(|b| (b.image, b.sampler)).collect())
            }
            Cmd::BeginRenderPass { pass, colors } => Seen::Pass(
                colors.iter().map(|c| (c.image, c.load)).collect(),
                (pass.has_depth != 0).then_some((pass.depth.image, pass.depth.load)),
            ),
            Cmd::UpdateBuffer { .. } => Seen::Block,
            Cmd::Draw(_) | Cmd::DrawIndexed(_) => Seen::Draw,
            Cmd::EndRenderPass => Seen::End,
            Cmd::End => break,
            _ => continue,
        });
    }
    v
}

fn record(s: &mut GuiState, dev: &FakeDevice, layers: &[GuiLayer], draws: &mut [GuiDraw]) -> GuiOut {
    let mut o = GuiOut::default();
    s.record(dev, layers, draws, &[], &[], 0, layers.len(), &mut o);
    o
}

const LOAD: u8 = LoadOp::Load as u8;
const CLEAR: u8 = LoadOp::Clear as u8;

#[test]
fn the_records_keep_the_size_the_shim_mirrors() {
    use core::mem::size_of;
    assert_eq!(size_of::<GuiBind>(), 8);
    assert_eq!(size_of::<GuiWinBind>(), 16);
    assert_eq!(size_of::<GuiLayer>(), 60);
    assert_eq!(size_of::<GuiDraw>(), 120);
    assert_eq!(size_of::<GuiView>(), 48);
    assert_eq!(size_of::<GuiFrame>(), 96);
    assert_eq!(size_of::<UiCmd>(), 104);
    assert_eq!(size_of::<GuiWin>(), 180);
    assert_eq!(size_of::<GuiTheme>(), 56);
    assert_eq!(size_of::<GuiOut>(), 24);
}

#[test]
fn nothing_records_before_a_flush_begins() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = GuiState::fresh(0);
    let o = record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 1)], &mut [draw(1)]);
    assert_eq!(o.status, status::BAD_SLOT);
    assert_eq!(s.begin(&dev, &GuiFrame::default(), &[], &EngineTerms::zeroed()), status::BAD_SLOT);
}

#[test]
fn a_screen_layer_draws_in_one_pass_binding_once() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    let o = record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 2)], &mut [draw(1), draw(1)]);
    assert_eq!((o.drawn, o.skipped, o.no_layout), (2, 0, 0));
    let full = Rect { x: 0, y: 0, w: 640, h: 480 };
    assert_eq!(
        seen(&o),
        vec![
            Seen::Block,
            Seen::Pass(vec![(SCREEN, LOAD)], Some((DEPTH, LOAD))),
            Seen::Viewport(full),
            Seen::Scissor(full),
            Seen::Pipe,
            Seen::Bind(1, vec![(TEX, LIN)]),
            Seen::Draw,
            Seen::Draw,
            Seen::End,
        ]
    );
    assert_eq!(dev.live("pipeline"), 1);
}

/// Oracle: the blend factors by hand, per draw: over, additive, and a draw with no blend.
#[test]
fn a_screen_whose_alpha_is_the_worlds_share_has_every_draw_scale_it() {
    let (zero, one, src_a, inv_a) =
        (BlendFactor::Zero as u8, BlendFactor::One as u8, BlendFactor::SrcAlpha as u8, BlendFactor::OneMinusSrcAlpha as u8);
    let factors = |b: AttachmentBlend| (b.enable, b.src_rgb, b.dst_rgb, b.src_a, b.dst_a);
    assert_eq!(factors(world_alpha_blend(OVER)), (1, src_a, inv_a, zero, inv_a));
    assert_eq!(factors(world_alpha_blend(1 + src_a * 16 + one)), (1, src_a, one, zero, one), "light added leaves the world whole");
    assert_eq!(factors(world_alpha_blend(0)), (1, one, zero, zero, zero), "a solid draw hides it");
    assert_eq!(factors(world_alpha_blend(1 + BlendFactor::DstColor as u8 * 16 + zero)), (1, BlendFactor::DstColor as u8, zero, zero, zero));

    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    s.frame.world_alpha = 1;
    record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 1)], &mut [draw(1)]);
    assert_eq!(dev.s.borrow().last_pipe.unwrap().blend[0].src_a, zero);
    // the same draw onto a screen whose alpha means nothing takes a pipeline of its own
    s.frame.world_alpha = 0;
    record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 1)], &mut [draw(1)]);
    assert_eq!(dev.live("pipeline"), 2);
}

#[test]
fn a_texture_change_rebinds_and_a_cleared_layer_clears_the_depth() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    let mut l = layer(0, VIEW_SCREEN, 0, 2);
    l.clear = 1;
    let mut b = draw(2);
    b.tex = GuiBind::default();
    let o = record(&mut s, &dev, &[l], &mut [draw(1), b]);
    let v = seen(&o);
    assert_eq!(v[1], Seen::Pass(vec![(SCREEN, LOAD)], Some((DEPTH, CLEAR))));
    // the second draw's texture did not resolve: the stand-in
    assert_eq!(v.iter().filter(|x| matches!(x, Seen::Bind(..))).count(), 2);
    assert!(v.contains(&Seen::Bind(1, vec![(STAND_IN, NEAR)])));
}

#[test]
fn a_draw_the_seam_has_no_twin_for_is_counted_not_drawn() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    let mut quads = draw(1);
    quads.prim = 7;
    let mut odd = draw(1);
    odd.dst = 0x304; // GL_DST_ALPHA: no twin
    let mut bare = draw(1);
    bare.layout = VertexLayoutId::NULL;
    let o = record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 3)], &mut [quads, odd, bare]);
    assert_eq!((o.drawn, o.skipped, o.no_layout), (0, 2, 1));
    assert!(!seen(&o).contains(&Seen::Draw));
}

#[test]
fn a_released_view_takes_nothing() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    let o = record(&mut s, &dev, &[layer(7, VIEW_RELEASED, 0, 1), layer(0, VIEW_SCREEN, 1, 1)], &mut [draw(1), draw(1)]);
    assert_eq!(o.drawn, 1);
    let passes: Vec<_> = seen(&o).into_iter().filter(|x| matches!(x, Seen::Pass(..))).collect();
    assert_eq!(passes, vec![Seen::Pass(vec![(SCREEN, LOAD)], Some((DEPTH, LOAD)))]);
}

#[test]
fn a_model_view_with_translucent_draws_is_solved_over_black_and_white() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let view = GuiView {
        colour: ImageId(910),
        depth: ImageId(911),
        black: ImageId(912),
        white: ImageId(913),
        w: 64,
        h: 64,
        tex: 7,
        bg: [0.0, 0.0, 0.0, 0.5],
        ..GuiView::default()
    };
    let mut s = begun(&dev, &[view]);
    let mut d = draw(1);
    d.dst = 1; // additive: always solved
    let mut l = layer(7, 0, 0, 1);
    l.w = 64;
    l.h = 64;
    // no solve program: drawn straight onto the view
    let o = record(&mut s, &dev, &[l], &mut [d]);
    let passes: Vec<_> = seen(&o).into_iter().filter(|x| matches!(x, Seen::Pass(..))).collect();
    assert_eq!(passes, vec![Seen::Pass(vec![(view.colour, CLEAR)], Some((view.depth, CLEAR)))]);

    let mut dd = Decl::empty();
    dd.loose("vec4", "uBg", 1);
    dd.opaque("sampler2D", "uBlack", 0, BIND_SAMPLED);
    dd.opaque("sampler2D", "uWhite", 1, BIND_SAMPLED);
    let fs = module(LOOSE_AT, &[T_VEC4], &[0]);
    assert_eq!(s.load(&dev, PROG_SOLVE, &dd.source(&bare(), &fs), false, true), 0);
    assert_eq!(s.begin(&dev, &frame(), &[view], &EngineTerms::zeroed()), status::READY);
    let o = record(&mut s, &dev, &[l], &mut [d]);
    assert_eq!(o.drawn, 2);
    let v = seen(&o);
    let passes: Vec<_> = v.iter().filter(|x| matches!(x, Seen::Pass(..))).collect();
    assert_eq!(
        passes,
        vec![
            &Seen::Pass(vec![(view.black, CLEAR)], Some((view.depth, CLEAR))),
            &Seen::Pass(vec![(view.white, CLEAR)], Some((view.depth, CLEAR))),
            &Seen::Pass(vec![(view.colour, CLEAR)], Some((view.depth, CLEAR))),
        ]
    );
    // the composite reads both halves, handed over before its pass
    assert!(v.contains(&Seen::Read(vec![view.black, view.white])));
    assert!(v.contains(&Seen::Bind(1, vec![(view.black, LIN), (view.white, LIN)])));
}

fn win() -> GuiWin {
    GuiWin {
        screen: SCREEN,
        depth: DEPTH,
        present_w: 640,
        present_h: 480,
        view_w: 640,
        view_h: 480,
        vtx: VTX,
        layout: LAYOUT,
        fmt: Format::Rgba8 as u8,
        ..GuiWin::default()
    }
}

fn cmd(alpha: f32) -> UiCmd {
    UiCmd { kind: 1, tex: 3, count: 6, alpha, ..UiCmd::default() }
}

#[test]
fn windows_share_a_block_and_a_bind_while_their_fill_holds() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    assert_eq!(load(&mut s, &dev, PROG_WINDOW + 1, "uScene", "uUnused", &["uTex", "uPal"]), 0);
    let mut clip = cmd(1.0);
    clip.clip = 1;
    clip.cx = 10;
    clip.cy = 20;
    clip.cw = 30;
    clip.ch = 40;
    let cmds = [cmd(1.0), cmd(1.0), cmd(0.5), clip];
    let binds = [GuiWinBind { tex: GuiBind { image: TEX, sampler: LIN }, pal: GuiBind::default() }; 4];
    let mut o = GuiOut::default();
    s.windows(&dev, &win(), &cmds, &binds, &[], &mut o);
    assert_eq!((o.drawn, o.skipped), (4, 0));
    let v = seen(&o);
    let binds_seen: Vec<_> = v.iter().filter(|x| matches!(x, Seen::Bind(..))).collect();
    // the first two share; the third fades, the fourth does not, so each fills its own
    assert_eq!(binds_seen.len(), 3);
    assert_eq!(binds_seen[0], &Seen::Bind(1, vec![(TEX, LIN), (STAND_IN, NEAR)]));
    let scissors: Vec<_> = v.iter().filter(|x| matches!(x, Seen::Scissor(_))).collect();
    let sc = window_scissor(true, 10, 20, 30, 40, 640, 480);
    assert_eq!(scissors.len(), 2);
    assert_eq!(scissors[1], &Seen::Scissor(Rect { x: sc.0, y: sc.1, w: sc.2, h: sc.3 }));
    assert_eq!(v.iter().filter(|x| **x == Seen::Pipe).count(), 1);
}

#[test]
fn the_theme_reveal_reads_its_snapshot_over_the_target() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    let t = GuiTheme { target: SCREEN, depth: DEPTH, snap: SNAP, w: 640, h: 480, fmt: Format::Rgba8 as u8, ..GuiTheme::default() };
    let mut o = GuiOut::default();
    // no reveal program: an empty pass, nothing drawn
    s.theme(&dev, &t, &mut o);
    assert_eq!(o.drawn, 0);
    let _ = seen(&o);
    assert_eq!(load_vec(&mut s, &dev, PROG_THEME, "uWave", "uGlow", "uSnap"), 0);
    s.theme(&dev, &t, &mut o);
    assert_eq!(o.drawn, 1);
    let full = Rect { x: 0, y: 0, w: 640, h: 480 };
    assert_eq!(
        seen(&o),
        vec![
            Seen::Read(vec![SNAP]),
            Seen::Block,
            Seen::Pass(vec![(SCREEN, LOAD)], Some((DEPTH, LOAD))),
            Seen::Pipe,
            Seen::Viewport(full),
            Seen::Scissor(full),
            Seen::Bind(1, vec![(SNAP, LIN)]),
            Seen::Draw,
            Seen::End,
        ]
    );
}

#[test]
fn the_area_change_reads_both_kept_pictures_and_their_depths() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    let (old, old_depth, new, new_depth) = (ImageId(41), ImageId(42), ImageId(43), ImageId(44));
    let t = GuiSwap { target: SCREEN, depth: DEPTH, old, old_depth, new, new_depth, w: 640, h: 480, fmt: Format::Rgba8 as u8, ..GuiSwap::default() };
    let mut o = GuiOut::default();
    s.swap(&dev, &GuiSwap { new_depth: ImageId::NULL, ..t }, &mut o);
    assert_eq!(o.status, status::BAD_SLOT, "a missing picture draws nothing");
    let mut d = Decl::empty();
    d.loose("vec4", "uOldAt", 1);
    d.loose("vec4", "uWhen", 1);
    for (i, n) in ["uOldTex", "uOldDepth", "uNewTex", "uNewDepth"].iter().enumerate() {
        d.opaque("sampler2D", n, i as u32, BIND_SAMPLED);
    }
    let fs = module(LOOSE_AT, &[T_VEC4, T_VEC4], &[0, 16]);
    assert!(!s.swap_ready(&dev, t.fmt), "no program yet");
    assert_eq!(s.load(&dev, PROG_SWAP, &d.source(&bare(), &fs), false, true), 0);
    assert!(s.swap_ready(&dev, t.fmt));
    s.swap(&dev, &t, &mut o);
    assert_eq!(o.drawn, 1);
    let v = seen(&o);
    assert_eq!(v[0], Seen::Read(vec![old, old_depth, new, new_depth]));
    assert!(v.contains(&Seen::Bind(1, vec![(old, LIN), (old_depth, NEAR), (new, LIN), (new_depth, NEAR)])));

    // while it waits, whole, it is also given to the thread that goes on with it, on the area left alone
    let t = GuiSwap { alpha: 1.0, when: [0.75, 1.0, 0.0, 0.25], ..t };
    s.swap(&dev, &t, &mut o);
    let _ = seen(&o);
    assert!(dev.s.borrow().looks.is_empty(), "no thread, nothing given");
    dev.s.borrow_mut().shows_on = true;
    assert!(s.swap_ready(&dev, t.fmt));
    let made = dev.live("pipeline");
    s.swap(&dev, &t, &mut o);
    let _ = seen(&o);
    assert_eq!(dev.live("pipeline"), made, "every pipeline was made ahead");
    for later in [GuiSwap { when: [0.75, 1.0, 0.1, 1.0], ..t }, GuiSwap { alpha: 0.5, ..t }, GuiSwap { words: 1, ..t }] {
        s.swap(&dev, &later, &mut o);
        let _ = seen(&o);
    }
    let looks = core::mem::take(&mut dev.s.borrow_mut().looks);
    assert_eq!(looks.len(), 1, "not once the new area comes, nor over an interface still seen, nor under words");
    assert_eq!((&looks[0].1, looks[0].2), (&vec![old.0, old_depth.0, old.0, old_depth.0], t.when));
}

#[test]
fn dropping_the_programs_lets_every_pipeline_go() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    let _ = seen(&record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 1)], &mut [draw(1)]));
    assert_eq!(dev.live("pipeline"), 1);
    s.drop_programs(&dev);
    assert_eq!((dev.live("pipeline"), dev.live("shader")), (0, 0));
    assert_eq!(s.has(PROG_GUI), 0);
}

#[test]
fn the_first_drawing_record_says_live_and_a_reload_says_it_again() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    assert!(!s.live);
    let o = record(&mut s, &dev, &[layer(7, VIEW_RELEASED, 0, 1)], &mut [draw(1)]);
    assert_eq!((o.status, o.drawn, s.live), (status::RECORDED, 0, false), "a record that drew nothing is not LIVE");
    let o = record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 1)], &mut [draw(1)]);
    assert_eq!((o.status, o.drawn, s.live), (status::RECORDED, 1, true));
    s.drop_programs(&dev);
    assert!(!s.live, "dropping the programs says LIVE again");
    let mut s = begun(&dev, &[]);
    let _ = record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 1)], &mut [draw(1)]);
    assert!(s.live);
    s.release(&dev);
    assert!(!s.live, "the shim's shader reload releases the pass and says LIVE again");
}

#[test]
fn a_failed_reload_keeps_the_program_that_drew() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let mut s = begun(&dev, &[]);
    let d = Decl::empty();
    // a refused text on a slot holding a program: the program stays, nothing is remembered as refused
    assert_ne!(s.load(&dev, PROG_GUI, &d.source(&bare(), &[1, 2, 3]), false, true), 0);
    assert_eq!(s.has(PROG_GUI), 1);
    // the same on an empty slot, last: refused
    assert_ne!(s.load(&dev, PROG_SOLVE, &d.source(&bare(), &[1, 2, 3]), false, true), 0);
    assert_eq!(s.has(PROG_SOLVE), 2);
}

#[test]
fn a_model_view_that_waits_for_a_pipeline_says_it_is_late() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let view = GuiView { colour: ImageId(910), depth: ImageId(911), w: 64, h: 64, tex: 7, ..GuiView::default() };
    let views = [GuiView::default(), GuiView::default(), view];
    let mut l = layer(7, 2, 0, 1);
    l.w = 64;
    l.h = 64;
    let label = {
        let mut s = begun(&dev, &views);
        assert_eq!(record(&mut s, &dev, &[l], &mut [draw(1)]).late, 0);
        let label = dev.s.borrow().live.iter().find(|o| o.0 == "pipeline").unwrap().2.clone();
        s.release(&dev);
        label
    };
    let mut s = begun(&dev, &views);
    dev.refuse(&label, Refusal::Later);
    let o = record(&mut s, &dev, &[l], &mut [draw(1)]);
    assert_eq!((o.drawn, o.late), (0, 1 << 2));
    let mut unplaced = draw(1);
    unplaced.vtx = BufferId::NULL;
    assert_eq!(record(&mut s, &dev, &[l], &mut [unplaced]).late, 1 << 2, "geometry not on the device");
    dev.s.borrow_mut().refuse.clear();
    let o = record(&mut s, &dev, &[l], &mut [draw(1)]);
    assert_eq!((o.drawn, o.late), (1, 0));
    s.release(&dev);
}

#[test]
fn a_draw_whose_pipeline_is_tried_again_sits_out_until_it_is_made() {
    let _serial = TEST_SERIAL.lock();
    let dev = FakeDevice::new(1);
    let label = {
        let mut s = begun(&dev, &[]);
        let _ = record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 1)], &mut [draw(1)]);
        let label = dev.s.borrow().live.iter().find(|o| o.0 == "pipeline").unwrap().2.clone();
        s.release(&dev);
        label
    };
    for (r, after) in [(Refusal::NotYet, 1), (Refusal::Later, 1), (Refusal::Driver, 0)] {
        let mut s = begun(&dev, &[]);
        dev.refuse(&label, r);
        for _ in 0..2 {
            assert_eq!(record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 1)], &mut [draw(1)]).drawn, 0, "{r:?}");
        }
        dev.s.borrow_mut().refuse.clear();
        let o = record(&mut s, &dev, &[layer(0, VIEW_SCREEN, 0, 1)], &mut [draw(1)]);
        assert_eq!((o.status, o.drawn), (status::RECORDED, after), "{r:?}");
        s.release(&dev);
    }
}
