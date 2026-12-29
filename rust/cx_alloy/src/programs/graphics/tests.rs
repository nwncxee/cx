//! The ladder against texts a test holds, a compiler that refuses chosen ones and a fake device: what is offered and in what
//! order, what is said and counted, when the target shape's stub stays, and when a program held stands.

use alloc::string::ToString;
use alloc::vec;

use cx_core::alloy::shader::program::Variant;
use cx_vk::error::Refusal;

use super::super::slots::tests::Picky;
use super::run as run_on;
use super::*;
use crate::as_game;
use crate::colour::COLOUR;
use crate::colour::program::{Ahead, PipeState, ProgHandle, Waits, register};
use crate::fake::FakeDevice;

/// The texts of one program: the chain's, the chain's with its regions at their stub, the shipped.
struct Three {
    now: Result<ResolvedText, &'static str>,
    stubs: ResolvedText,
    ships: ResolvedText,
    stub: bool,
    asked: Vec<&'static str>,
}

fn pair(mark: &str) -> ResolvedText {
    ResolvedText {
        vs: "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n".into(),
        fs: format!("#version 460 core\nout vec4 o;\nvoid main() {{ o = vec4(1.0); }}\n// {mark}\n"),
        ..ResolvedText::default()
    }
}

/// Three texts of their own.
fn three() -> Three {
    Three { now: Ok(pair("OVERRIDE")), stubs: pair("STUB"), ships: pair("SHIPS"), stub: false, asked: Vec::new() }
}

/// Nothing overridden: one text whatever is asked.
fn plain() -> Three {
    Three { now: Ok(pair("SHIPS")), stubs: pair("SHIPS"), ..three() }
}

impl Texts for Three {
    fn text(&mut self, embedded: bool, _: &mut dyn Log) -> Result<ResolvedText, &'static str> {
        self.asked.push(if embedded { "ships" } else if self.stub { "stub" } else { "now" });
        match (embedded, self.stub) {
            (true, _) => Ok(self.ships.clone()),
            (_, true) => Ok(self.stubs.clone()),
            _ => self.now.clone(),
        }
    }

    fn stubbed(&mut self) -> bool {
        self.stub
    }

    fn stub(&mut self, on: bool) {
        self.stub = on;
    }
}

const fn key(id: Id) -> Key {
    Key { id, variant: Variant::PLAIN }
}

struct Ran {
    end: End,
    lost: Vec<String>,
    /// The text each offer was of.
    offers: Vec<&'static str>,
    said: Vec<String>,
}

impl Ran {
    fn drew(&self) -> &'static str {
        match &self.end {
            End::Kept(_) => "kept",
            End::Made(m) if m.embedded => "embedded",
            End::Made(_) => "made",
            End::Nothing => "nothing",
        }
    }
}

fn run(id: Id, ask: Ask, held: Option<(Prints, bool)>, t: &mut Three, no: &[&'static str], device: &[&str]) -> Ran {
    let with = Picky { refuse: no.to_vec(), ..Picky::default() };
    let (mut offers, mut log) = (Vec::new(), Vec::new());
    let mut take = |o: &Offer| {
        let of = ["OVERRIDE", "STUB", "SHIPS"].into_iter().find(|m| o.text.fs.contains(m)).unwrap_or("?");
        offers.push(of);
        !device.contains(&of)
    };
    let (end, lost) = climb(key(id), ask, held, t, DeviceOpts::default(), &with, &mut take, &mut log);
    Ran { end, lost, offers, said: log.into_iter().map(|(_, l): (bool, String)| l).collect() }
}

const NOW: Ask = Ask { embedded: false, no_fallback: false };
const LOST: &str =
    "AlloyRenderer: Lit's shader override did not build (logged above) -- falling back to the embedded stage";
const TARGET: &str = "AlloyRenderer: the server's inc_target.shd does not compile in Alloy's Lit program -- Alloy's target \
                      shape draws until the module changes";

#[test]
fn the_first_text_that_is_taken_ends_the_ladder() {
    let mut t = three();
    let r = run(Id::Lit, NOW, None, &mut t, &[], &[]);
    assert_eq!((r.drew(), r.offers, r.said.len(), r.lost.len()), ("made", vec!["OVERRIDE"], 0, 0));
    assert_eq!((t.asked, t.stub), (vec!["now"], false));
}

#[test]
fn a_world_program_tries_its_regions_stub_before_it_gives_an_override_up() {
    let mut t = three();
    let r = run(Id::Lit, NOW, None, &mut t, &["OVERRIDE"], &[]);
    assert_eq!((r.drew(), r.offers, r.lost.len()), ("made", vec!["STUB"], 0));
    assert_eq!(r.said, ["AlloyRenderer: the Vulkan Lit program did not compile -- no OVERRIDE", TARGET]);
    assert!(t.stub, "the stub stays for the module");
    // the next one starts from it, and does not try it twice
    let r = run(Id::Lit, NOW, None, &mut t, &["STUB"], &[]);
    assert_eq!((r.drew(), r.offers, r.said[1].as_str()), ("embedded", vec!["SHIPS"], LOST));
    assert!(t.stub);
}

#[test]
fn a_stub_that_does_not_build_either_is_taken_back() {
    for (no, device, offers) in [
        (&["OVERRIDE", "STUB"][..], &[][..], vec!["SHIPS"]),
        (&[], &["OVERRIDE", "STUB"], vec!["OVERRIDE", "STUB", "SHIPS"]),
    ] {
        let mut t = three();
        let r = run(Id::Lit, NOW, None, &mut t, no, device);
        assert_eq!((r.drew(), r.offers, r.lost), ("embedded", offers, vec!["Lit".to_string()]));
        assert_eq!(r.said.last().unwrap(), LOST);
        assert!(!t.stub);
        assert_eq!(t.asked, ["now", "stub", "ships"]);
    }
}

#[test]
fn a_text_that_is_the_refused_one_again_is_not_built_again() {
    let mut t = plain();
    let r = run(Id::Lit, NOW, None, &mut t, &[], &["SHIPS"]);
    assert_eq!((r.drew(), r.offers, r.said.len(), r.lost.len()), ("nothing", vec!["SHIPS"], 0, 0));
    assert!(!t.stub);
}

#[test]
fn who_asks_may_forbid_the_way_down() {
    let ask = Ask { no_fallback: true, ..NOW };
    let r = run(Id::GrassBlade, ask, None, &mut three(), &["OVERRIDE", "STUB"], &[]);
    assert_eq!((r.drew(), r.offers.len(), r.lost.len(), r.said.len()), ("nothing", 0, 0, 2));
    let mut t = three();
    let r = run(Id::Lit, Ask { embedded: true, ..NOW }, None, &mut t, &["SHIPS"], &[]);
    assert_eq!((r.drew(), t.asked.clone()), ("nothing", vec!["ships"]));
    let r = run(Id::Lit, Ask { embedded: true, ..NOW }, None, &mut t, &[], &[]);
    assert_eq!(r.drew(), "embedded");
}

#[test]
fn an_effect_goes_straight_to_its_shipped_stages_under_its_own_name() {
    let line = |who, to| format!("AlloyRenderer: {who} shader override did not build (logged above) -- falling back to {to}");
    for (id, who, note, to) in [
        (Id::Halos, "halos'", "halos", STAGE),
        (Id::Rain, "rain's", "rain", STAGE),
        (Id::Snow, "snow's", "snow", STAGE),
        (Id::Splashes, "splash's", "splash", STAGE),
        (Id::StormSky, "storm sky", "storm sky", "embedded"),
        (Id::StormBolts, "storm bolt", "storm bolts", "embedded"),
    ] {
        let mut t = three();
        let r = run(id, NOW, None, &mut t, &["OVERRIDE"], &[]);
        assert_eq!((r.drew(), r.offers), ("embedded", vec!["SHIPS"]), "{id:?}");
        assert_eq!((r.said[1..].to_vec(), r.lost), (vec![line(who, to)], vec![note.to_string()]));
        assert_eq!((t.asked, t.stub), (vec!["now", "ships"], false));
    }
    for id in [Id::LitDeferredNoSun, Id::LitDeferredNoSoft] {
        let r = run(id, NOW, None, &mut three(), &["OVERRIDE"], &[]);
        assert_eq!((r.drew(), r.said.len(), r.lost.len()), ("embedded", 1, 0), "said by the program it is a twin of");
    }
    for id in [Id::Beams, Id::RainMotion, Id::LightmapBake, Id::CasterDepth] {
        let mut t = three();
        assert_eq!(run(id, NOW, None, &mut t, &["OVERRIDE"], &[]).drew(), "nothing", "{id:?}");
        assert_eq!(t.asked, ["now"]);
    }
}

#[test]
fn a_program_with_no_text_or_no_vulkan_form_is_said_and_passed_over() {
    let mut t = Three { now: Err("why not"), stubs: pair("SHIPS"), ..three() };
    let r = run(Id::GrassMotion, NOW, None, &mut t, &[], &[]);
    assert_eq!(r.said[0], "AlloyRenderer: the Vulkan GrassMotion program did not translate -- why not");
    assert_eq!(r.drew(), "made", "the stub's text, which has one");
    let r = run(Id::RainMotion, NOW, None, &mut Three { now: Err("why not"), ..three() }, &[], &[]);
    assert_eq!((r.drew(), r.offers.len()), ("nothing", 0));
}

fn prints(r: &Ran) -> Prints {
    match &r.end {
        End::Made(m) => m.prints,
        End::Kept(p) => *p,
        End::Nothing => panic!("nothing made"),
    }
}

#[test]
fn a_program_of_the_same_text_stands() {
    let made = run(Id::Water, NOW, None, &mut three(), &[], &[]);
    let held = prints(&made);
    let again = run(Id::Water, NOW, Some((held, false)), &mut three(), &["void"], &["OVERRIDE"]);
    assert_eq!((again.drew(), again.offers.len()), ("kept", 0), "neither compiled nor offered");
    // another GL text of the same Vulkan one: it stands under the new text
    let sampled = |decl: &str| Three { now: Ok(ResolvedText { fs: pair(decl).fs.replace("// ", ""), ..pair("") }), ..three() };
    let bound = run(Id::Water, NOW, None, &mut sampled("uniform sampler2D uTex;"), &[], &[]);
    let held_too = Some((prints(&bound), false));
    let near = run(Id::Water, NOW, held_too, &mut sampled("layout(binding = 0) uniform sampler2D uTex;"), &[], &[]);
    assert_eq!(near.drew(), "kept");
    assert!(prints(&near).vk == prints(&bound).vk && prints(&near).gl != prints(&bound).gl);
    // a program of the shipped stages is built again when the chain's are asked for, whatever they say
    let r = run(Id::Water, NOW, Some((held, true)), &mut three(), &[], &[]);
    assert_eq!(r.drew(), "made");
    let mut t = three();
    t.now = Ok(pair("STUB"));
    let r = run(Id::Water, NOW, Some((held, false)), &mut t, &[], &[]);
    assert_eq!((r.drew(), r.offers), ("made", vec!["STUB"]), "another text is built");
}

#[test]
fn a_contract_broken_is_counted_each_time_it_is_read() {
    let mut t = three();
    t.now = Ok(ResolvedText { fell_back: true, ..pair("OVERRIDE") });
    t.stubs.fell_back = true;
    let r = run(Id::GrassBlade, NOW, None, &mut t, &["OVERRIDE", "STUB"], &[]);
    let blades = "GrassField Vulkan Blades";
    assert_eq!(r.lost, [blades, blades, "GrassBlade"]);
}

#[test]
fn a_fragment_stage_tells_what_it_writes() {
    let of = |ts: &str, fs: &str| writes(&GlslProgramOut { ts: ts.into(), fs: fs.into(), ..Default::default() });
    assert_eq!(of("", "oReflN fragReact"), WRITES_REFLECTION | WRITES_REACTIVE);
    assert_eq!(of("", "#define CX_BLENDED_LIT 1\noReflN oFolAlbedo"), WRITES_FOLIAGE);
    assert_eq!(of("task", "fragReact"), 0);
}

/// A program on a device: its modules live as long as it does, and its handle no longer.
#[test]
fn a_program_is_held_until_it_is_freed() {
    let _g = as_game();
    let (dev, with, opts) = (FakeDevice::new(901), Picky::default(), DeviceOpts::default());
    let ask = |id, held| get(Some(&dev), key(id), NOW, held, opts, &with);
    let a = ask(Id::Beams, 0);
    assert!(a.made && a.handle != 0 && !a.embedded);
    assert!(dev.has("vk beams vs") && dev.has("vk beams fs"));
    let seen = super::with(&dev, a.handle, |v| (v.shaders, v.declares.loose.len(), v.writes)).unwrap();
    assert!(!seen.0[0].is_null() && seen.0[2].is_null() && seen.1 > 0);
    assert_eq!(ask(Id::Beams, a.handle).handle, a.handle, "its text stands");
    assert_eq!(current(&dev, a.handle, opts), (CURRENT_GL | CURRENT_VK, None));
    let b = ask(Id::Particles, a.handle);
    assert_ne!(b.handle, a.handle, "another program's handle holds nothing for this one");
    assert!(free(&dev, a.handle) && !free(&dev, a.handle));
    assert!(super::with(&dev, a.handle, |_| ()).is_none());
    let c = ask(Id::RainMesh, 0);
    assert!(super::with(&dev, a.handle, |_| ()).is_none(), "its place taken, not its handle");
    let mesh = super::with(&dev, c.handle, |v| v.shaders).unwrap();
    assert!(mesh[0].is_null() && !mesh[2].is_null() && !mesh[3].is_null());
    let bake = ask(Id::LightmapBake, 0);
    assert!(dev.has("vk lightmap bake gs"));
    assert!(super::with(&FakeDevice::new(902), bake.handle, |_| ()).is_none(), "another device's");
    for g in [b, c, bake] {
        assert!(free(&dev, g.handle));
    }
    assert_eq!(dev.live("shader"), 0);
}

#[test]
fn a_module_the_device_refuses_leaves_none_behind() {
    let _g = as_game();
    let (dev, with, opts) = (FakeDevice::new(903), Picky::default(), DeviceOpts::default());
    dev.refuse("vk beams fs", Refusal::BadArg);
    let r = get(Some(&dev), key(Id::Beams), NOW, 0, opts, &with);
    assert_eq!((r.made, r.handle, dev.live("shader")), (false, 0, 0));
    let none = get(None::<&FakeDevice>, key(Id::Beams), NOW, 0, opts, &with);
    assert_eq!(none, Got::default(), "no device and no seam");
}

#[test]
fn a_refused_pipeline_sends_a_program_on_and_frees_it() {
    let _g = as_game();
    let (dev, with, opts) = (FakeDevice::new(904), Picky::default(), DeviceOpts::default());
    for id in [Id::Halos, Id::Beams] {
        let a = get(Some(&dev), key(id), NOW, 0, opts, &with);
        let b = next(&dev, a.handle, opts, &with);
        assert_eq!(b, Got::default(), "the shipped text is the one refused");
        assert_eq!(dev.live("shader"), 0);
    }
    assert_eq!(next(&dev, 7, opts, &with), Got::default());
}

#[test]
fn an_override_whose_pipeline_is_refused_gives_way_to_the_shipped_stages() {
    let _g = as_game();
    let (dev, with, opts) = (FakeDevice::new(907), Picky::default(), DeviceOpts::default());
    let k = key(Id::Halos);
    let made = |t: &mut Three| {
        run_on(Some(&dev), Some(k), |take| climb(k, NOW, None, t, opts, &with, take, &mut HostLog)).0
    };
    let a = made(&mut three());
    let b = next_of(&dev, a.handle, |_| three(), opts, &with);
    assert!(b.made && b.embedded && b.handle != a.handle);
    assert_eq!((b.lost.as_slice(), dev.live("shader")), (&["halos".to_string()][..], 2));
    let c = next_of(&dev, b.handle, |_| three(), opts, &with);
    assert_eq!((c, dev.live("shader")), (Got::default(), 0), "there is nothing after those");
}

#[test]
fn a_device_gone_takes_its_programs() {
    let _g = as_game();
    let (dev, with, opts) = (FakeDevice::new(905), Picky::default(), DeviceOpts::default());
    let a = get(Some(&dev), key(Id::Beams), NOW, 0, opts, &with);
    crate::forget_device(905);
    assert!(!free(&dev, a.handle));
    let again = FakeDevice::new(905);
    let b = get(Some(&again), key(Id::Beams), NOW, a.handle, opts, &with);
    assert!(b.handle != a.handle && super::with(&again, a.handle, |_| ()).is_none());
    assert!(free(&again, b.handle));
}

#[test]
fn a_text_the_shim_gives_is_built_as_it_stands() {
    let _g = as_game();
    let (dev, opts, t) = (FakeDevice::new(906), DeviceOpts::default(), pair("GIVEN"));
    let of = |with: &Picky| of_text(&dev, "golden", (&t.vs, &t.fs), &BTreeMap::new(), Form::default(), opts, with);
    let a = of(&Picky::default());
    assert!(dev.has("vk golden vs") && a.made);
    assert_eq!(current(&dev, a.handle, opts), (0, None), "no program of the table");
    assert_eq!(next(&dev, a.handle, opts, &Picky::default()), Got::default());
    assert_eq!(dev.live("shader"), 0);
    assert!(!of(&Picky { refuse: vec!["GIVEN"], ..Picky::default() }).made);
}

#[test]
fn every_program_has_a_name_of_its_own() {
    let labels: Vec<String> = program::IDS.iter().map(|&id| spec(id).label).collect();
    for (i, l) in labels.iter().enumerate() {
        assert!(!labels[..i].contains(l), "{l} names two programs");
    }
}

/// What `colour::program::register` hands the records: the program's own modules and the plan of what it declares.
#[test]
fn a_program_is_registered_by_its_handle_alone() {
    use crate::colour::declared;
    let _g = as_game();
    let (dev, with, opts) = (FakeDevice::new(908), Picky::default(), DeviceOpts::default());
    let of = |id| get(Some(&dev), key(id), NOW, 0, opts, &with).handle;
    let (bake, mesh) = (of(Id::LightmapBake), of(Id::RainMesh));
    let h = register(&dev, bake);
    let (shaders, plan) = super::with(&dev, bake, |v| (v.shaders, declared::build(&v.declares.opaques))).unwrap();
    {
        let c = COLOUR.lock();
        let p = c.prog(&dev, h).expect("registered");
        let s = p.stages;
        assert_eq!([s.vs, s.fs, s.ts, s.ms, s.gs], shaders);
        assert_eq!(p.label, "lightmap bake");
        assert!(!plan.is_empty() && p.plan() == plan);
    }
    let m = register(&dev, mesh);
    {
        let c = COLOUR.lock();
        let s = c.prog(&dev, m).expect("a mesh program has no vertex stage and is registered all the same").stages;
        assert!(s.vs.is_null() && s.gs.is_null() && !s.ts.is_null() && !s.ms.is_null() && !s.fs.is_null());
    }
    assert_eq!(register(&FakeDevice::new(909), bake), 0, "another device's");
    assert!(COLOUR.lock().remove(&dev, m) && COLOUR.lock().remove(&dev, h) && free(&dev, bake) && free(&dev, mesh));
    assert_eq!(register(&dev, bake), 0, "freed");
}

/// What a pass of the shim's does about its program: it takes the first text whose pipeline is not refused as it asks, draws with
/// that one, and takes one again when a refusal is told it has not heard.
struct Pass {
    id: Id,
    texts: fn() -> Three,
    held: Option<(Got, ProgHandle)>,
    /// The overrides counted as lost.
    lost: usize,
}

impl Pass {
    /// One whose first pipeline is still being built.
    fn new(id: Id, texts: fn() -> Three, dev: &FakeDevice) -> Self {
        let mut p = Self { id, texts, held: None, lost: 0 };
        dev.s.borrow_mut().busy = true;
        p.take(dev);
        assert!(!p.frame(dev));
        dev.s.borrow_mut().busy = false;
        p
    }

    fn take(&mut self, dev: &FakeDevice) {
        let (with, opts, k) = (Picky::default(), DeviceOpts::default(), key(self.id));
        let first = |take: &mut dyn FnMut(&Offer) -> bool| {
            climb(k, NOW, None, &mut (self.texts)(), opts, &with, take, &mut HostLog)
        };
        let mut got = run_on(Some(dev), Some(k), first).0;
        while got.made {
            self.lost += got.lost.len();
            let h = register(dev, got.handle);
            if COLOUR.lock().prewarm(dev, h, &PipeState::default(), "test") != Ahead::Refused {
                self.held = Some((got, h));
                return;
            }
            COLOUR.lock().remove(dev, h);
            got = next_of(dev, got.handle, |_| (self.texts)(), opts, &with);
        }
    }

    fn lets_go(&mut self, dev: &FakeDevice) {
        let Some((got, h)) = self.held.take() else { return };
        assert!(COLOUR.lock().remove(dev, h) && free(dev, got.handle));
        assert_eq!(dev.live("shader") + dev.live("pipeline"), 0);
    }

    /// Whether it drew in this frame.
    fn frame(&mut self, dev: &FakeDevice) -> bool {
        let told = COLOUR.lock().take_unheard(dev);
        if told != 0 {
            assert_eq!(told, 1 << self.id as u32);
            self.lets_go(dev);
            self.take(dev);
        }
        let Some((_, h)) = self.held else { return false };
        COLOUR.lock().pipeline(dev, h, &PipeState::default(), "test").is_some()
    }
}

#[test]
fn an_override_refused_as_it_is_drawn_gives_way_to_the_shipped_stages_once() {
    let _g = as_game();
    COLOUR.lock().set_waits(Waits::None);
    let dev = FakeDevice::new(910);
    let mut p = Pass::new(Id::Halos, three, &dev);
    dev.refuse("vk halos test", Refusal::NotYet);
    for why in [Refusal::NotYet, Refusal::Later] {
        dev.s.borrow_mut().refuse[0].1 = why;
        assert!(!p.frame(&dev) && !p.frame(&dev));
        assert!(p.held.as_ref().is_some_and(|(g, _)| !g.embedded), "one that is tried again is still on its way");
    }
    dev.s.borrow_mut().refuse[0].1 = Refusal::Driver;
    assert!(!p.frame(&dev), "the draw that finds it refused");
    dev.s.borrow_mut().refuse.clear();
    let builds = dev.s.borrow().builds;
    for _ in 0..3 {
        assert!(p.frame(&dev));
    }
    assert!(p.held.as_ref().is_some_and(|(g, _)| g.embedded));
    assert_eq!((p.lost, dev.s.borrow().builds - builds), (1, 1), "said once, and the override not built again");
    p.lets_go(&dev);
    COLOUR.lock().set_waits(Waits::All);
}

#[test]
fn shipped_stages_refused_as_they_are_drawn_are_not_built_again_before_a_reload() {
    let _g = as_game();
    COLOUR.lock().set_waits(Waits::None);
    // of a program nothing overrides, and of one whose override was refused before them
    for (at, id, texts, rounds) in [(911, Id::Beams, plain as fn() -> Three, 1), (912, Id::Halos, three, 2)] {
        let dev = FakeDevice::new(at);
        let mut p = Pass::new(id, texts, &dev);
        dev.refuse(&format!("vk {} test", spec(id).label), Refusal::BadArg);
        for round in 0..rounds {
            assert!(p.held.is_some(), "{id:?}: round {round}");
            assert!(!p.frame(&dev), "the draw that finds it refused");
            dev.s.borrow_mut().busy = true;
            assert!(!p.frame(&dev), "the next text's pipeline, where there is one, is being built");
            dev.s.borrow_mut().busy = false;
        }
        let builds = dev.s.borrow().builds;
        for _ in 0..3 {
            assert!(p.held.is_none() && !p.frame(&dev));
            p.take(&dev);
        }
        assert_eq!((dev.s.borrow().builds, dev.live("shader")), (builds, 0), "{id:?}: refused without asking the driver");
        COLOUR.lock().edge();
        dev.s.borrow_mut().refuse.clear();
        p.take(&dev);
        assert!(p.frame(&dev), "{id:?}: a reload asks anew");
        p.lets_go(&dev);
    }
    COLOUR.lock().set_waits(Waits::All);
}
