//! The slots against a compiler that refuses chosen texts and a fake device: what a pass is offered, in what order, what is
//! said and counted on the way, and that a refusal at the bottom is a value.

use alloc::string::ToString;
use alloc::vec;
use core::cell::RefCell;

use cx_core::graphics::vk::glsl::types::BIND_SAMPLED;
use cx_vk::types::ShaderKind;

use super::*;
use crate::as_game;
use crate::fake::FakeDevice;
use crate::reflect::tests::bare;

/// Refuses every text that holds one of `refuse`; anything else is a module that declares nothing. Keeps the names asked.
#[derive(Default)]
pub(crate) struct Picky {
    pub refuse: Vec<&'static str>,
    pub asked: RefCell<Vec<String>>,
}

impl Compiler for Picky {
    fn compile(&self, text: &str, name: &str, _kind: ShaderKind) -> Result<Vec<u8>, String> {
        self.asked.borrow_mut().push(name.into());
        match self.refuse.iter().find(|r| text.contains(**r)) {
            Some(r) => Err(format!("no {r}")),
            None => Ok(bare()),
        }
    }
}

const SLOT: Slot = Slot::chain("resolve", "PostChainVk resolve", "cx_resolve_fs", "the resolve");

fn stage(body: &str) -> String {
    format!("#version 460 core\nuniform sampler2D uSrc;\nout vec4 o;\nvoid main() {{ o = texture(uSrc, vec2(0.0)); }} // {body}\n")
}

fn two() -> Ladder {
    let vs = "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n".to_string();
    let rung = |fs: &str, last| Rung { vs: vs.clone(), fs: stage(fs), last };
    Ladder { rungs: vec![rung("OVERRIDE", false), rung("SHIPPED", true)], refused: false }
}

/// What the pass was handed: whether it had both modules, and whether it was the last.
type Handed = Vec<(bool, bool)>;

fn run(ladder: &Ladder, with: &Picky, mut code: impl FnMut(usize) -> u8) -> (Loaded, Handed, Vec<(bool, String)>) {
    let (mut handed, mut log) = (Handed::new(), Vec::new());
    let mut take = |s: &reflect::Source, last| {
        handed.push((!s.vs.is_empty() && !s.fs.is_empty(), last));
        if s.fs.is_empty() { BAD as u8 } else { code(handed.len() - 1) }
    };
    let out = climb(&SLOT, ladder, &[], &Sizes::new(), DeviceOpts::default(), with, &mut take, &mut log);
    (out, handed, log)
}

const LOST: &str = "PostChainVk: the resolve's override did not build (logged above) -- building the embedded stage";

#[test]
fn a_taken_override_ends_the_climb() {
    let with = Picky::default();
    let (out, handed, log) = run(&two(), &with, |_| 0);
    assert_eq!((out.code, out.lost.len(), handed, log.len()), (0, 0, vec![(true, false)], 0));
    assert_eq!(*with.asked.borrow(), ["vk post resolve vs", "vk post resolve fs"]);
    assert!(out.declared.opaques.iter().any(|o| o.name == "uSrc" && o.kind == BIND_SAMPLED));
}

#[test]
fn an_override_the_compiler_refuses_gives_way_to_the_shipped_text() {
    let (out, handed, log) = run(&two(), &Picky { refuse: vec!["OVERRIDE"], ..Picky::default() }, |_| 0);
    assert_eq!((out.code, handed), (0, vec![(false, false), (true, true)]));
    assert_eq!(out.lost, ["post resolve"]);
    let said: Vec<&str> = log.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(said, ["ReflectedProgram: post resolve did not compile -- no OVERRIDE", LOST]);
    assert!(log.iter().all(|(always, _)| *always));
}

#[test]
fn an_override_the_pass_refuses_gives_way_too() {
    let (out, handed, log) = run(&two(), &Picky::default(), |i| if i == 0 { 3 } else { 0 });
    assert_eq!((out.code, handed), (0, vec![(true, false), (true, true)]));
    let said: Vec<&str> = log.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(said, ["ReflectedProgram: post resolve was REFUSED by its pass (3)", LOST]);
}

#[test]
fn a_ladder_refused_to_the_bottom_is_a_value() {
    let (out, handed, _) = run(&two(), &Picky { refuse: vec!["void main"], ..Picky::default() }, |_| 0);
    assert_eq!((out.code, handed), (BAD, vec![(false, false), (false, true)]));
    let stood_down = Ladder { refused: true, ..Ladder::default() };
    let (out, handed, _) = run(&stood_down, &Picky::default(), |_| 0);
    assert_eq!((out.code, handed.len(), out.lost), (NOTHING, 0, vec!["post resolve".to_string()]));
}

#[test]
fn both_stages_are_compiled_whatever_the_first_ones_fate() {
    let with = Picky { refuse: vec!["gl_Position"], ..Picky::default() };
    let t = slots::translate(&SLOT, &two().rungs[0], &[], &Sizes::new(), DeviceOpts::default(), &mut Vec::new()).unwrap();
    assert_eq!(build(&t, "x", &with), Err(BuildError::Compile("no gl_Position".into())));
    assert_eq!(*with.asked.borrow(), ["vk x vs", "vk x fs"]);
    let bad = GlslProgramOut { error: Some("why".into()), ..Default::default() };
    assert_eq!(build(&bad, "x", &with), Err(BuildError::Text("why".into())));
    assert_eq!(with.asked.borrow().len(), 2, "a text with no Vulkan form is not compiled");
}

#[test]
#[cfg_attr(miri, ignore = "safe code, and half a minute of it interpreted")]
fn every_slot_has_a_program_and_no_other_does() {
    let slots = |pass| (0..300).filter(|&s| find(pass, s).is_some()).count();
    let want = [
        (PASS_RESOLVE, 1),
        (PASS_BLOOM, 2),
        (PASS_POST_AUX, 5),
        (PASS_STACK, stack::SLOTS),
        (PASS_COVER, 2),
        (PASS_OIT, 2),
        (PASS_SSR, 3),
        (PASS_HIGHLIGHT, 3),
        (PASS_GUI, 6),
    ];
    for (pass, n) in want {
        assert_eq!(slots(pass), n, "pass {pass}");
    }
    assert_eq!((0..=255).map(slots).sum::<usize>(), want.iter().map(|w| w.1).sum::<usize>());
    let (edge, weight) = (find(PASS_STACK, 10).unwrap(), find(PASS_STACK, 15).unwrap());
    assert_eq!((edge.label, edge.preset, weight.label, weight.preset), ("SMAA edges", Some(2), "SMAA weights", Some(3)));
    assert!(find(PASS_RESOLVE, u32::from(resolve::SLOT_RESOLVE)).unwrap().tail);
}

/// Not under Miri, as the tests of [`super::super::dispatch`].
#[cfg(not(miri))]
#[test]
fn every_shipped_slot_translates() {
    let _g = crate::TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for pass in 0..=255 {
        for slot in (0..32).filter(|&s| find(pass, s).is_some()) {
            // fbpost's shipped text is the hosted chain's
            let hosted = stage("");
            let h = (pass == PASS_STACK && slot == 4).then_some(Hosted { fs: &hosted, images: None });
            assert_eq!(text(pass, slot, h, DeviceOpts::default()).unwrap().error, None, "{pass}.{slot}");
        }
    }
    assert_eq!(text(PASS_GUI, 6, None, DeviceOpts::default()), None);
}

#[test]
fn a_form_is_read_from_its_word() {
    assert_eq!(Form::of(0xff), Some(Form::Plain(At::default())));
    assert_eq!(Form::of(0x1008_00ff), Some(Form::Plain(At { side: 8, wave: true, packed: false })));
    assert_eq!(Form::of(0x2010_03ff), Some(Form::Owned(At { side: 16, wave: false, packed: true })));
    assert_eq!(Form::of(0x0005_01ff), Some(Form::Weighted { of: 5, front: true }));
    assert_eq!(Form::of(0x02ff), Some(Form::Weighted { of: 0, front: false }));
    assert_eq!((Form::of(0), Form::of(0x4ff), Form::of(0x4000_00ff)), (None, None, None));
}

#[test]
fn nothing_loads_without_a_device_or_off_the_games_thread() {
    let _g = as_game();
    let (dev, opts) = (FakeDevice::new(1), DeviceOpts::default());
    let code = |dev, pass| load(dev, pass, 0, None, opts).code;
    assert_eq!(code(None::<&FakeDevice>, PASS_BLOOM), BAD);
    assert_eq!(code(Some(&dev), 255), u32::from(status::BAD_SLOT));
    // Miri's host layer gives every thread one id
    if cfg!(not(miri)) {
        std::thread::spawn(chain::claim_game_thread).join().unwrap();
        assert_eq!(code(Some(&dev), PASS_BLOOM), BAD);
        assert_eq!(load_interface(Some(&dev), 9, "x", ("", ""), &BTreeMap::new(), opts), BAD);
        chain::claim_game_thread();
    }
    assert_eq!(dev.live("shader"), 0);
}

#[test]
#[cfg_attr(miri, ignore = "safe code, and a quarter of a minute of it interpreted")]
fn a_weighted_pass_is_made_of_the_text_its_program_took() {
    let _g = as_game();
    let (dev, opts, with) = (FakeDevice::new(0x51), DeviceOpts::default(), Picky::default());
    let of = 40;
    let make = |id, front, with: &Picky| weighted(Some(&dev), id, of, front, opts, with).code;
    assert_eq!(make(41, true, &with), NOTHING, "there is no such program");
    let fs = "#version 460 core\nlayout(std140, binding = 1) uniform G { vec4 uGui[4]; };\nout vec4 frag;\nvoid main() { frag = uGui[0]; }\n";
    let put = |fs: &str| {
        let t = slots::plain("#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n", fs, &BTreeMap::new(), opts);
        let b = build(&t, "pair", &with).unwrap();
        assert_eq!(gui::GUI.lock().load(&dev, of, &b.source("pair"), false, true), 0);
        gui::GUI.lock().keep_text(of, "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n", fs);
    };
    put("#version 460 core\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n");
    assert_eq!(make(41, true, &with), NOTHING, "a stage that writes no `frag` has none");
    put(fs);
    with.asked.borrow_mut().clear();
    assert_eq!((make(41, true, &with), make(42, false, &with)), (0, 0));
    assert_eq!(*with.asked.borrow(), ["vk pair front vs", "vk pair front fs", "vk pair accumulation vs", "vk pair accumulation fs"]);
    let picky = Picky { refuse: vec!["CxModelShade"], ..Picky::default() };
    assert_eq!(make(43, true, &picky), BAD);
    gui::GUI.lock().drop_programs(&dev);
}
