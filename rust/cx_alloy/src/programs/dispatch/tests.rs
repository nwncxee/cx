//! The dispatches against a compiler that refuses chosen texts and a fake device: what a pass is offered, in what order,
//! what is said and counted on the way, and that a refusal at the bottom is a value the pass has been told of.

use alloc::string::ToString;

use cx_core::alloy::shader::overrides::{Lookup, Source};
use cx_core::alloy::shader::source::get;
use cx_core::alloy::shader::tokens::Sizes;

use super::super::slots::tests::Picky;
use super::*;
use crate::TEST_SERIAL;
use crate::fake::FakeDevice;

const REFUSED: u8 = Refusal::BadArg.code();

/// A chain with one file in it: a text, or a module.
struct One(&'static str, Result<String, Vec<u8>>);

impl Source for One {
    fn shd(&mut self, resref: &str) -> Lookup {
        match &self.1 {
            _ if resref != self.0 => Lookup::Absent,
            Ok(t) => Lookup::Text(t.clone()),
            Err(_) => Lookup::Module,
        }
    }

    fn module(&mut self, resref: &str) -> Option<Vec<u8>> {
        self.1.as_ref().err().filter(|_| resref == self.0).cloned()
    }
}

fn own(file: &str) -> String {
    get(&format!("{file}.glsl"), &mut Vec::new())
}

/// `file` with a line in it a [`Picky`] can refuse.
fn over(file: &'static str) -> One {
    One(file, Ok(own(file) + "\n// OVERRIDE\n"))
}

fn nothing() -> One {
    One("", Err(Vec::new()))
}

/// What the pass was handed: whether it had a module, and whether it was the last.
type Handed = Vec<(bool, bool)>;

const AT: At = At { side: 8, wave: false, packed: true };

/// `d` over `chain`; a module the pass is handed is answered with `code`'s answer for its turn.
fn run(d: &Dispatch, mut chain: One, with: &Picky, mut code: impl FnMut(usize) -> u8) -> (Loaded, Handed, Vec<String>) {
    let sizes = Sizes { cluster_cap: 64, sort_cap: 64, dyn_spheres: 16, cubes: 32, group: 8, ..Sizes::new() };
    let (mut handed, mut log) = (Handed::new(), Vec::new());
    let mut next = |from, log: &mut dyn Log| dispatch::resolve(d, AT, from, &sizes, &mut chain, log);
    let mut take = |o: &Offer| {
        handed.push((!o.a.is_empty(), o.last));
        if o.a.is_empty() { REFUSED } else { code(handed.len() - 1) }
    };
    let out = climb(d, &mut next, DeviceOpts::default(), with, &mut take, &mut log);
    (out, handed, log.into_iter().map(|(_, l): (bool, String)| l).collect())
}

fn refuses(text: &'static str) -> Picky {
    Picky { refuse: [text].into(), ..Picky::default() }
}

const HELD: Dispatch = Dispatch::held("walk", "cx_deferred_cs");
const LOST: &str = "AlloyRenderer: walk's override did not build (logged above) -- building the embedded stage";
const SPD: Dispatch = Dispatch::chained("chain", "cx_spd_c", Plain::File, true);
const SSAO: Dispatch = Dispatch::pair(Who::Ssao, "ao", "cx_post_vs", "cx_ssao_fs", true);

#[test]
fn a_taken_override_ends_the_climb() {
    let (out, handed, log) = run(&HELD, over("cx_deferred_cs"), &Picky::default(), |_| 0);
    assert_eq!((out.code, out.lost, out.external, handed), (0, 0, true, [(true, false)].into()));
    let n = out.declares.opaques.len();
    assert_eq!(log, [format!("AlloyRenderer: walk is built -- 0 loose members, {n} declarations")]);
    assert!(n > 0);
}

#[test]
fn an_override_the_compiler_refuses_is_passed_over_for_the_shipped_stage() {
    let with = refuses("// OVERRIDE");
    let (out, handed, log) = run(&HELD, over("cx_deferred_cs"), &with, |_| 0);
    assert_eq!((out.code, out.lost, out.external, handed), (0, 1, false, [(true, true)].into()));
    assert_eq!(log[..2], ["AlloyRenderer: walk did not compile -- no // OVERRIDE".to_string(), LOST.into()]);
    assert_eq!(*with.asked.borrow(), ["walk", "walk"]);
}

#[test]
fn an_override_the_pass_refuses_gives_way_too() {
    let (out, handed, log) = run(&HELD, over("cx_deferred_cs"), &Picky::default(), |i| if i == 0 { 3 } else { 0 });
    assert_eq!((out.code, out.lost, handed), (0, 1, [(true, false), (true, true)].into()));
    assert_eq!(log[0], LOST);
}

#[test]
fn a_shipped_stage_that_does_not_build_ends_with_nothing_offered_for_good() {
    let (out, handed, log) = run(&HELD, nothing(), &refuses("void main"), |_| 0);
    assert_eq!((out.code, out.lost, handed), (REFUSED.into(), 0, [(false, true)].into()));
    assert_eq!(log, ["AlloyRenderer: walk did not compile -- no void main"]);
    let (out, handed, _) = run(&HELD, over("cx_deferred_cs"), &refuses("void main"), |_| 0);
    assert_eq!((out.code, out.lost, handed), (REFUSED.into(), 1, [(false, true)].into()));
    // the device's refusal of the last text is the last word
    let (out, handed, _) = run(&HELD, nothing(), &Picky::default(), |_| 5);
    assert_eq!((out.code, handed), (5, [(true, true)].into()));
    assert_eq!((out.pipe, out.declares), (PipelineId::NULL, GlslProgramOut::default()));
}

#[test]
fn a_stage_with_no_text_is_a_refusal() {
    let lib = own("cx_chartbuf").replace("struct CxChart", "struct CxChart { vec4 old; };\nstruct CxChartNew");
    let with = Picky::default();
    let (out, handed, _) = run(&HELD, One("cx_chartbuf", Ok(lib)), &with, |_| 0);
    assert_eq!((out.code, handed, with.asked.borrow().len()), (REFUSED.into(), [(false, true)].into(), 0));
}

#[test]
fn a_stood_down_override_counts_once() {
    let loose = "#version 460 core\nlayout(local_size_x = 1) in;\nuniform mat4 uInvVp;\nvoid main() { }\n";
    let (out, handed, _) = run(&HELD, One("cx_deferred_cs", Ok(loose.into())), &Picky::default(), |_| 0);
    assert_eq!((out.code, out.lost, out.external, handed), (0, 1, false, [(true, true)].into()));
}

#[test]
fn a_chained_override_that_does_not_compile_is_offered_empty() {
    let (out, handed, log) = run(&SPD, over("cx_spd_c"), &refuses("// OVERRIDE"), |_| 0);
    assert_eq!((out.code, out.lost, handed), (0, 1, [(false, false), (true, true)].into()));
    let lost = "AlloyRenderer: chain's cx_spd_c override did not build (logged above) -- building the embedded stage";
    assert_eq!(log, ["AlloyRenderer: chain did not compile -- no // OVERRIDE", lost]);
    let uncounted = Dispatch::chained("half", "cx_spd_c", Plain::HiZHalf, false);
    let (out, handed, log) = run(&uncounted, over("cx_spd_c"), &refuses("// OVERRIDE"), |_| 0);
    assert_eq!((out.lost, handed.len(), log.len()), (0, 2, 2), "said, and not counted");
}

#[test]
fn a_pairs_stages_are_both_compiled_and_name_the_first_refusal() {
    let with = Picky { refuse: ["gl_Position", "// OVERRIDE"].into(), ..Picky::default() };
    let (out, handed, log) = run(&SSAO, over("cx_ssao_fs"), &with, |_| 0);
    assert_eq!((out.code, out.lost, handed), (REFUSED.into(), 1, [(false, true)].into()));
    assert_eq!(*with.asked.borrow(), ["ao vs", "ao fs", "ao vs", "ao fs"]);
    let lost = "SsaoPassVk: ao's override did not build (logged above) -- falling back to the embedded stage";
    let vs = "SsaoPassVk: ao did not compile -- no gl_Position";
    assert_eq!(log, [vs, lost, vs]);
    let mine = own("cx_ssao_fs").replace("void main()", "uniform vec4 uMine;\nvoid main()");
    let mine = mine.replace("fragColor", "fragColor");
    let (out, handed, log) = run(&SSAO, One("cx_ssao_fs", Ok(mine)), &Picky::default(), |_| 0);
    assert_eq!((out.code, out.lost, handed), (0, 1, [(true, true)].into()));
    assert!(log[0].starts_with("SsaoPassVk: ao declares 1 loose uniforms (uMine first)"), "{log:?}");
}

/// A compute module that binds nothing: header, capability, entry point.
fn authored() -> Vec<u8> {
    let words = [0x0723_0203u32, 1 << 16 | 3 << 8, 0, 5, 0, 2 << 16 | 17, 1, 5 << 16 | 15, 5, 1, 0x6E69_616D, 0];
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

#[test]
fn an_authors_module_stands_in_for_the_compile_when_it_passes() {
    let with = Picky::default();
    let (out, handed, log) = run(&HELD, One("cx_deferred_cs", Err(authored())), &with, |_| 0);
    assert_eq!((out.code, out.lost, out.external, handed), (0, 0, true, [(true, true)].into()));
    assert!(with.asked.borrow().is_empty() && out.layout == Layout::default());
    assert!(log[0].contains("Alloy accepts (48 bytes) -- it IS walk, and none of the text machinery ran for it"));
    // the pair takes one for its fragment stage alone, and this one is a compute stage's
    let (out, handed, log) = run(&SSAO, One("cx_ssao_fs", Err(authored())), &with, |_| 0);
    assert_eq!((out.code, out.external, handed), (0, false, [(true, true)].into()));
    assert!(log[0].contains("not the Fragment stage's 4. ao fs builds from the stage this extender ships"), "{log:?}");
}

#[test]
fn every_dispatch_translates_and_names_its_pass() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut n = 0;
    for pass in 0..=255 {
        for slot in (0..64).filter(|&s| find(pass, s).is_some()) {
            assert!(slots::find(pass, slot).is_none(), "{pass}.{slot} is loaded one way");
            for wave in [false, true] {
                let t = text(pass, slot, At { wave, ..AT }, From::Embedded, DeviceOpts::default()).unwrap().0;
                assert_eq!(t.error, None, "{pass}.{slot}");
                assert!(t.cs.contains("#version") || t.fs.contains("#version"), "{pass}.{slot}");
            }
            n += 1;
        }
    }
    assert_eq!(n, COUNT);
}

/// The dispatches the table holds.
const COUNT: usize = 17 + 14 + 15 + 21;

/// A pass on a device: what it holds of a load, what it asks for again, and what a caller that owns the pipeline gets.
#[test]
fn a_load_ends_in_its_pass_or_with_its_caller() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dev, opts) = (FakeDevice::new(77), DeviceOpts::default());
    let hdr = (PASS_HDR_SPACE, u32::from(hdr_space::SLOT_SPACE));
    let load = |at, owned, with: &Picky| load(Some(&dev), at, AT, owned, opts, with);
    let out = load(hdr, true, &Picky::default());
    assert_eq!((out.code, dev.live("pipeline")), (0, 1));
    assert!(!out.pipe.is_null());
    dev.drop_pipeline(out.pipe);
    let out = load(hdr, false, &Picky::default());
    assert_eq!((out.code, out.pipe, dev.live("pipeline")), (0, PipelineId::NULL, 1));
    let out = load(hdr, false, &refuses("void main"));
    assert_eq!((out.code, dev.live("pipeline")), (REFUSED.into(), 0), "a refused text drops the one before it");
    dev.refuse("vk hdr space bracket", Refusal::BadArg);
    assert_ne!(load(hdr, false, &Picky::default()).code, 0);
    let ao = load((PASS_SSAO, u32::from(ssao::SLOT_BLUR)), true, &Picky::default());
    assert_eq!((ao.code, dev.live("pipeline"), dev.live("shader")), (0, 1, 0));
    dev.drop_pipeline(ao.pipe);
    assert_eq!(load((PASS_SSAO, 9), true, &Picky::default()).code, u32::from(status::BAD_SLOT));
    let none = super::load(None::<&FakeDevice>, hdr, AT, false, opts, &Picky::default());
    assert_eq!(none.code, u32::from(REFUSED), "no device and no seam");
    crate::drop_programs(&dev, PASS_HDR_SPACE);
}
