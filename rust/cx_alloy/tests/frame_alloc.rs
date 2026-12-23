//! What every frame's binds go through allocates nothing: a counting allocator round it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use bytemuck::Zeroable;
use cx_alloy::colour::plan::{PlanEntry, SetScratch, class, sampled};
use cx_alloy::deferred::plan::{DispatchFrame, DispatchImages, DispatchPlan};
use cx_alloy::frame::arena::ARENAS;
use cx_alloy::frame::dispatch::{self, DISPATCHES, DispatchTerms, PassIn, SetIn};
use cx_alloy::frame::engine::{EngineTerms, STD140_BYTES};
use cx_alloy::frame::feat::FeatTerms;
use cx_alloy::frame::fill::{BindTerms, FILLS, LitTerms, Terms, kind};
use cx_alloy::reflect::{Loose, LooseField, Span};
use cx_vk::types::BufferId;

struct Counting;

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        COUNT.with(|c| c.set(c.get() + 1));
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

#[test]
fn a_frames_arena_allocates_nothing_once_open() {
    assert!(!ARENAS.lock().open(0, BufferId(1), 256).is_null());
    let pass = [1u8; 5744];
    // the texture table is made by the first look into it
    EngineTerms::zeroed().index_noise(0, None);
    let _ = cx_host::services::alloy::owned_textures::vk_bound(5, 0);
    let names = "uVPuCoverVpscriptableVec16";
    let field = |at, len, offset, bytes| LooseField { name: Span { at, len }, offset, bytes, stride: 0, ints: 0 };
    let fields = [field(0, 3, 0, 64), field(3, 8, 64, 64), field(11, 15, 128, 16)];
    let fill = FILLS.lock().add(0, Loose::of_shim("test", names, &fields, 144).unwrap());
    let (mut bind, feat, lit) = (BindTerms::zeroed(), FeatTerms::zeroed(), LitTerms::zeroed());
    bind.kind = kind::LIT;
    // a walk that declares its blocks, a texture by the engine's name and one of its own
    let plan = [(class::UBO, 0, 0), (class::UBO, 4, 0), (class::SSBO, 8, 0), (class::SAMPLED, 12, sampled::TEX_UNIT), (class::SAMPLED, 3, 0)]
        .map(|(class, binding, kind)| PlanEntry { class, binding, kind, ..PlanEntry::default() });
    let walk = Loose::of_shim("test", names, &fields, 144).unwrap();
    let walk = DISPATCHES.lock().add(0, walk, DispatchPlan::of(&plan, |_| "").unwrap());
    let (of, binds, images) = (DispatchTerms::zeroed(), DispatchFrame::zeroed(), DispatchImages::default());
    let before = COUNT.with(Cell::get);
    for frame in 0..8 {
        let (mut terms, mut engine) = (EngineTerms::zeroed(), [0u8; STD140_BYTES]);
        terms.tail.noise = [5, 1 << 31];
        terms.index_noise(3, Some(frame as i64));
        assert_eq!(terms.write(false, &mut engine), STD140_BYTES);
        ARENAS.lock().head(0, |h| {
            h.rewind();
            assert!(h.pass(&pass, frame, 1.0, 0) >= 0 && h.engine(&engine) >= 0);
            let from = h.used;
            assert!(h.pass(&pass, frame, 1.0, from) >= from);
            h.abandon(from);
        });
        let mut at = -1;
        for k in 0..4 {
            bind.vp[0] = (k / 2) as f32;
            let was = at;
            at = FILLS.lock().stage(0, fill, &Terms { bind: &bind, feat: &feat, lit: Some(&lit), native: None }, at);
            assert!(at >= 0 && (at == was) == (k % 2 == 1), "every second fill comes out as the one before");
        }
        let t = dispatch::Terms { of: &of, feat: None, lit: None, table: None, fog: None, slots: &[1.0; 64], dark: &[] };
        let shared = PassIn { block: &pass, stamp: frame, mips: 1.0, since: 0 };
        let (set, mut out) = (SetIn { frame: &binds, images: &images, named: &[], now: 0 }, SetScratch::default());
        assert!(DISPATCHES.lock().stage(0, walk, &t, Some(&shared), Some((&set, &mut out))).is_some());
        assert_eq!((out.bindings().uniforms.len(), out.bindings().sampled.len()), (2, 2));
        assert_eq!(ARENAS.lock().lend(0, 0, |a| a.stage(&[3; 64]).is_some()), Some(true));
    }
    assert_eq!(COUNT.with(Cell::get) - before, 0);
}
