//! A native stage's pass against a compiler that refuses chosen texts and a fake device: which wrapper is tried when, what
//! is said, and that a refusal is a value.

use alloc::vec::Vec;

use super::*;

const PASS: Pass = Pass { resref: "cxdemo_vol", what: "Vulkan pass (cx_demo: cxdemo_vol)", images: &[] };
const BODY: &str = "#version 460 core\nlayout(local_size_x = 4) in;\nuniform vec4 uMine;\nvoid main() { }\n";
const TAKEN: &str = "Vulkan pass (cx_demo: cxdemo_vol): the cx_pass_cs override did not build -- taking the embedded wrapper";

/// Refuses every text that holds this; anything else is a module that binds nothing, or `binds` one.
#[derive(Default)]
struct Bare {
    refuse: Option<&'static str>,
    binds: Option<u32>,
}

impl Compiler for Bare {
    fn compile(&self, text: &str, _: &str, _: ShaderKind) -> Result<Vec<u8>, String> {
        if let Some(r) = self.refuse.filter(|r| text.contains(r)) {
            return Err(format!("no {r}"));
        }
        let bound = self.binds.map(|b| [4 << 16 | 71, 4, 33, b]);
        let words = [0x0723_0203u32, 1 << 16 | 3 << 8, 0, 5, 0].into_iter().chain(bound.into_iter().flatten());
        Ok(words.flat_map(u32::to_le_bytes).collect())
    }
}

/// Climbs over an override of the wrapper that adds `over`, and a shipped one that adds `shipped`; the device refuses the
/// first `refused` pipelines. How many it was asked for comes with it.
fn run(over: Option<&str>, shipped: &str, with: &Bare, refused: usize) -> (Option<Made>, usize, Vec<(bool, String)>) {
    let (mut log, mut asked) = (Vec::new(), 0);
    let mut next = |o, _: &mut dyn Log| if o { over.map(|t| format!("{BODY}{t}")) } else { Some(format!("{BODY}{shipped}")) };
    let mut make = |o: &Offer| {
        assert!(o.last && !o.a.is_empty() && o.label == PASS.what);
        asked += 1;
        (asked > refused).then_some(PipelineId(asked as u32))
    };
    let made = climb(&PASS, &mut next, DeviceOpts::default(), with, &mut make, &mut log);
    (made, asked, log)
}

fn refuses(text: &'static str) -> Bare {
    Bare { refuse: Some(text), ..Bare::default() }
}

#[test]
fn the_wrappers_override_is_tried_first() {
    let (made, asked, log) = run(Some("// OVER\n"), "", &Bare::default(), 0);
    let made = made.unwrap();
    assert_eq!((made.pipe, made.group, asked, log.len()), (PipelineId(1), [4, 1, 1], 1, 0));
    assert_eq!(made.declares.loose.len(), 1);
    assert_eq!(made.layout, Layout::default(), "the module keeps no loose block");
}

#[test]
fn a_lost_override_gives_way_to_the_shipped_wrapper() {
    let (made, asked, log) = run(Some("// OVER\n"), "", &refuses("// OVER"), 0);
    assert_eq!((made.unwrap().pipe, asked), (PipelineId(1), 1));
    let why = "StageResources: Vulkan pass (cx_demo: cxdemo_vol) did not compile -- no // OVER";
    assert_eq!(log, [(true, why.into()), (false, TAKEN.into())]);
    // the device says its own refusal
    let (made, asked, log) = run(Some("// OVER\n"), "", &Bare::default(), 1);
    assert_eq!((made.unwrap().pipe, asked, log), (PipelineId(2), 2, [(false, TAKEN.into())].into()));
}

#[test]
fn a_shipped_wrapper_that_does_not_build_is_the_end() {
    let (made, asked, log) = run(None, "", &refuses("void main"), 0);
    assert_eq!((made, asked, log.len()), (None, 0, 1));
    let (made, asked, log) = run(None, "", &Bare::default(), 1);
    assert_eq!((made, asked, log.len()), (None, 1, 0));
    let (made, _, log) = run(None, "layout(std430, binding = 2) buffer CxLights { vec4 v[]; };\n", &Bare::default(), 0);
    let why = "StageResources: Vulkan pass (cx_demo: cxdemo_vol) declares block CxLights, which a pass has no buffer for on Vulkan";
    assert_eq!((made, log), (None, [(true, why.into())].into()));
    let (made, _, log) = run(None, "layout(rgba8) uniform writeonly image2D cxGone;\n", &Bare::default(), 0);
    assert!(made.is_none() && log.len() == 1, "an image nothing gives a unit: {log:?}");
}

#[test]
fn a_binding_no_declaration_names_is_not_run() {
    let mut log: Vec<(bool, String)> = Vec::new();
    let mut next = |over: bool, _: &mut dyn Log| (!over).then(|| BODY.into());
    let made = climb(&PASS, &mut next, DeviceOpts::default(), &Bare { binds: Some(90), ..Bare::default() }, &mut |_| Some(PipelineId(1)), &mut log);
    let why = "StageResources: Vulkan pass (cx_demo: cxdemo_vol) reads set 0 binding 90, which its translation names no \
               resource for -- not run";
    assert_eq!((made, log), (None, [(true, why.into())].into()));
}

/// Not under Miri, as the tests of [`super::super::dispatch`].
#[cfg(not(miri))]
#[test]
fn a_load_ends_with_a_pipeline_of_the_callers_or_none() {
    use crate::{TEST_SERIAL, fake::FakeDevice};
    use cx_vk::error::Refusal;
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dev, opts) = (FakeDevice::new(78), DeviceOpts::default());
    let made = load(Some(&dev), &PASS, opts, &Bare::default()).unwrap();
    assert_eq!((dev.live("pipeline"), made.group), (1, [1; 3]), "with no chain the wrapper's stub stands");
    dev.drop_pipeline(made.pipe);
    dev.refuse(PASS.what, Refusal::BadArg);
    assert_eq!(load(Some(&dev), &PASS, opts, &Bare::default()), None);
    assert_eq!(load(None::<&FakeDevice>, &PASS, opts, &Bare::default()), None);
    assert_eq!(text(&PASS, opts).error, None);
}
