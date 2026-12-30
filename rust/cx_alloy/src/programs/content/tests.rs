//! Pairs over the fake device, with a compiler that refuses chosen texts, the queue stepped by hand: what is queued and in
//! what order, what an ask finds, and that nothing overtaken is taken.

use alloc::string::ToString;
use alloc::vec;

use cx_vk::error::Refusal as Refused;
use cx_vk::types::ShaderKind;

use super::super::slots::tests::Picky;
use super::*;
use crate::as_game;
use crate::fake::FakeDevice;

/// A pair of texts of its own, held as `feat`.
pub(in crate::programs) fn hold(feat: u32, mark: &str) -> Pairs {
    let pair = Pair {
        vs: "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n".into(),
        fs: format!("#version 460 core\nout vec4 oReflN;\nvoid main() {{ oReflN = vec4(1.0); }}\n// {mark}\n"),
        ..Pair::default()
    };
    let mut s = CONTENT.lock();
    let id = s.number();
    s.pairs.insert(id, Held { feat, pair: Arc::new(pair), made: BTreeMap::new() });
    id
}

const DEV: DeviceOpts = DeviceOpts { scalar_blocks: false };

fn ask(dev: &FakeDevice, p: Pairs, v: Variant) -> Polled {
    poll(Some(dev), p, v, "", DEV, false)
}

fn settle(with: &Picky) -> usize {
    core::iter::from_fn(|| worker::step(with).then_some(())).count()
}

fn fresh() {
    worker::stop();
    clear();
}

fn refused(why: &str, units: bool) -> Polled {
    Polled::Refused(Refusal { why: why.into(), units })
}

#[test]
fn a_program_is_queued_once_and_made_when_it_is_compiled() {
    let _g = as_game();
    fresh();
    let (dev, with, p) = (FakeDevice::new(911), Picky::default(), hold(7, "A"));
    assert_eq!(poll(None::<&FakeDevice>, p, Variant::Deferred, "", DEV, true), Polled::Unasked, "a peek asks for nothing");
    assert_eq!(settle(&with), 0);
    for _ in 0..3 {
        assert_eq!(ask(&dev, p, Variant::Deferred), Polled::Waiting);
    }
    assert_eq!(settle(&with), 1);
    assert_eq!(*with.asked.borrow(), ["vk content 7 Deferred vs", "vk content 7 Deferred fs"]);
    assert_eq!(poll(None::<&FakeDevice>, p, Variant::Deferred, "", DEV, true), Polled::Ready(0), "no device, no program");
    let Polled::Ready(h) = ask(&dev, p, Variant::Deferred) else { panic!("it is compiled") };
    let seen = graphics::with(&dev, h, |v| (v.label.to_string(), v.writes, v.shaders.iter().filter(|s| s.0 != 0).count()));
    assert_eq!(seen, Some(("content 7 Deferred".into(), graphics::WRITES_REFLECTION, 2)));
    // another device, or the same one asked again, has a program of its own from the same modules
    let Polled::Ready(again) = ask(&dev, p, Variant::Deferred) else { panic!("it is still compiled") };
    assert!(again != h && settle(&with) == 0);
    assert!(graphics::free(&dev, h) && graphics::free(&dev, again));
    release(p);
}

#[test]
fn what_is_on_screen_is_compiled_ahead_of_the_twins() {
    let _g = as_game();
    fresh();
    let (dev, with, p) = (FakeDevice::new(911), Picky::default(), hold(3, "A"));
    for v in [
        Variant::CasterLayer,
        Variant::Depth,
        Variant::Forward,
        Variant::Deferred,
        Variant::Caster,
        Variant::DeferredNoSun,
        Variant::Decal,
    ] {
        assert_eq!(ask(&dev, p, v), Polled::Waiting);
    }
    assert_eq!(settle(&with), 7);
    let order: Vec<String> = with.asked.borrow().iter().step_by(2).cloned().collect();
    let want = ["Forward", "Deferred", "DeferredNoSun", "Decal", "CasterLayer", "Depth", "Caster"].map(|v| format!("vk content 3 {v} vs"));
    assert_eq!(order, want);
    // only the deferred two fill the G-buffer, though every text names its outputs
    for (v, writes) in [
        (Variant::Depth, 0),
        (Variant::Decal, 0),
        (Variant::Deferred, graphics::WRITES_REFLECTION),
        (Variant::DeferredNoSun, graphics::WRITES_REFLECTION),
    ] {
        let Polled::Ready(h) = ask(&dev, p, v) else { panic!("compiled") };
        assert_eq!(graphics::with(&dev, h, |v| v.writes), Some(writes), "{v:?}");
        graphics::free(&dev, h);
    }
    release(p);
}

#[test]
fn a_refusal_is_kept_and_says_why() {
    let _g = as_game();
    fresh();
    let (dev, with) = (FakeDevice::new(911), Picky { refuse: vec!["BROKEN"], ..Picky::default() });
    let (bad, good) = (hold(4, "BROKEN"), hold(5, "GOOD"));
    for p in [bad, good] {
        ask(&dev, p, Variant::Forward);
    }
    assert_eq!(settle(&with), 2);
    let why = "AlloyRenderer: the Vulkan content 4 Forward program did not compile -- no BROKEN";
    for _ in 0..2 {
        assert_eq!(ask(&dev, bad, Variant::Forward), refused(why, false));
    }
    assert!(matches!(ask(&dev, good, Variant::Forward), Polled::Ready(h) if graphics::free(&dev, h)));
    assert_eq!(settle(&with), 0, "neither is compiled again");
    release(bad);
    release(good);
}

#[test]
fn images_that_cannot_be_bound_are_the_native_stages_refusal() {
    let _g = as_game();
    fresh();
    let (dev, with, p) = (FakeDevice::new(911), Picky::default(), hold(6, "A"));
    let fs = "#version 460 core\nuniform sampler3D cxA;\nout vec4 o;\nvoid main() { o = texture(cxA, vec3(0.0)); }\n";
    CONTENT.lock().pairs.get_mut(&p).unwrap().pair = Arc::new(Pair { fs: fs.into(), ..Pair::default() });
    assert_eq!(poll(Some(&dev), p, Variant::Depth, "0cxA\n", DEV, false), Polled::Waiting);
    settle(&with);
    assert_eq!(ask(&dev, p, Variant::Depth), refused("`cxA` is declared 3D but its cx_image is 2d", true));
    assert!(with.asked.borrow().is_empty());
    release(p);
}

/// Compiles as [`Picky`] does and drops or clears the pair from under the job first.
struct Overtaken<'a>(&'a dyn Fn());

impl Compiler for Overtaken<'_> {
    fn compile(&self, text: &str, name: &str, kind: ShaderKind) -> Result<Vec<u8>, String> {
        (self.0)();
        Picky::default().compile(text, name, kind)
    }
}

#[test]
fn a_job_that_was_overtaken_leaves_nothing() {
    let _g = as_game();
    fresh();
    let (dev, with) = (FakeDevice::new(911), Picky::default());
    // released or cleared while it waits: it is not compiled
    let p = hold(8, "A");
    ask(&dev, p, Variant::Deferred);
    clear();
    let q = hold(9, "A");
    ask(&dev, q, Variant::Deferred);
    release(q);
    assert_eq!((settle(&with), with.asked.borrow().len()), (2, 0));
    assert_eq!(ask(&dev, q, Variant::Deferred), Polled::Unasked);
    // ... and while it compiles: its modules are not taken for the later ask's
    ask(&dev, p, Variant::Deferred);
    let again = || {
        clear();
        ask(&FakeDevice::new(911), p, Variant::Deferred);
    };
    assert!(worker::step(&Overtaken(&again)));
    assert_eq!(ask(&dev, p, Variant::Deferred), Polled::Waiting);
    assert!(settle(&with) >= 1);
    assert!(matches!(ask(&dev, p, Variant::Deferred), Polled::Ready(h) if graphics::free(&dev, h)));
    release(p);
}

#[test]
fn a_device_that_refuses_a_module_leaves_none() {
    let _g = as_game();
    fresh();
    let (dev, p) = (FakeDevice::new(911), hold(1, "A"));
    ask(&dev, p, Variant::Forward);
    settle(&Picky::default());
    dev.refuse("vk content 1 Forward fs", Refused::BadArg);
    assert_eq!(ask(&dev, p, Variant::Forward), refused("", false));
    assert_eq!(dev.live("shader"), 0);
    release(p);
}

#[test]
fn each_block_layout_has_a_program_of_its_own() {
    let _g = as_game();
    fresh();
    let (dev, with, p) = (FakeDevice::new(911), Picky::default(), hold(8, "A"));
    let scalar = DeviceOpts { scalar_blocks: true };
    assert_eq!(ask(&dev, p, Variant::Forward), Polled::Waiting);
    settle(&with);
    assert_eq!(poll(Some(&dev), p, Variant::Forward, "", scalar, true), Polled::Unasked, "the std140 one does not answer for it");
    assert_eq!(poll(Some(&dev), p, Variant::Forward, "", scalar, false), Polled::Waiting);
    settle(&with);
    for d in [DEV, scalar] {
        assert!(matches!(poll(Some(&dev), p, Variant::Forward, "", d, true), Polled::Ready(h) if graphics::free(&dev, h)));
    }
    release(p);
}
