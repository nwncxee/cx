//! Cuts over the fake device, the worker's queue stepped by hand: what is queued, what it is made from, who gets it, and that
//! the program it is cut of has the last word.

use alloc::string::ToString;
use alloc::vec;

use cx_core::alloy::shader::program::Id;
use cx_vk::error::Refusal as Refused;
use cx_vk::types::ShaderKind;

use super::super::super::content;
use super::super::super::slots::tests::Picky;
use super::super::{Ask, WRITES_REFLECTION, free, get, with};
use super::*;
use crate::as_game;
use crate::fake::FakeDevice;

const OPTS: DeviceOpts = DeviceOpts { scalar_blocks: false };

fn stock(dev: &FakeDevice, id: Id) -> Handle {
    get(Some(dev), Key { id, variant: Variant::PLAIN }, Ask::default(), 0, OPTS, &Picky::default()).handle
}

fn settle(with: &dyn Compiler) -> usize {
    core::iter::from_fn(|| worker::step(with).then_some(())).count()
}

fn fresh() {
    worker::stop();
    content::clear();
}

/// Refuses nothing and keeps the fragment stages it is given; runs `first` ahead of each.
struct Keeps<'a>(core::cell::RefCell<Vec<(String, String)>>, &'a dyn Fn());

impl Compiler for Keeps<'_> {
    fn compile(&self, text: &str, name: &str, kind: ShaderKind) -> Result<Vec<u8>, String> {
        (self.1)();
        if kind == ShaderKind::Fragment {
            self.0.borrow_mut().push((name.into(), text.into()));
        }
        Picky::default().compile(text, name, kind)
    }
}

fn keeps(first: &dyn Fn()) -> Keeps<'_> {
    Keeps(Default::default(), first)
}

#[test]
fn a_cut_is_queued_once_and_given_once() {
    let _g = as_game();
    fresh();
    let (dev, by) = (FakeDevice::new(921), keeps(&|| ()));
    let whole = stock(&dev, Id::LitDeferredNoSun);
    for _ in 0..3 {
        assert_eq!(poll(&dev, whole, Surfaces::Dry, OPTS), Polled::Waiting);
    }
    assert_eq!(poll(&dev, whole, Surfaces::Rain, OPTS), Polled::Waiting);
    assert_eq!(settle(&by), 2, "one job a cut, whoever asks");
    let texts = by.0.borrow();
    assert_eq!(texts.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["vk LitDeferredNoSun Dry fs", "vk LitDeferredNoSun Rain fs"]);
    let lacks = |at: usize, what: &str| texts[at].1.contains(&format!("#define {what} 1\n"));
    assert!(lacks(0, "CX_NO_RAIN") && lacks(0, "CX_NO_SNOW") && lacks(0, "CX_NO_STAINS") && lacks(0, "CX_DEFERRED_SUN"));
    assert!(!lacks(1, "CX_NO_RAIN") && lacks(1, "CX_NO_SNOW") && lacks(1, "CX_NO_STAINS"));
    let Polled::Ready(dry) = poll(&dev, whole, Surfaces::Dry, OPTS) else { panic!("it is compiled") };
    let (label, declares) = with(&dev, dry, |v| (v.label.to_string(), v.declares.clone())).unwrap();
    assert_eq!(label, "LitDeferredNoSun Dry");
    assert_eq!(with(&dev, whole, |v| v.declares.clone()), Some(declares), "it is filled and bound as the whole one is");
    assert_eq!(poll(&dev, whole, Surfaces::Dry, OPTS), Polled::Unasked, "whoever asked has it");
    assert_eq!(poll(&dev, dry, Surfaces::Dry, OPTS), Polled::Unasked, "a cut has no cuts");
    assert_eq!(settle(&by), 0);
    // the cut nobody took goes with its program, the one that was taken stays its holder's
    assert!(free(&dev, whole) && dev.live("shader") == 2);
    assert_eq!(poll(&dev, whole, Surfaces::Rain, OPTS), Polled::Unasked);
    assert!(free(&dev, dry) && dev.live("shader") == 0);
}

#[test]
fn a_program_has_the_cuts_that_pay() {
    let _g = as_game();
    fresh();
    let dev = FakeDevice::new(922);
    let has = |h| Surfaces::CUTS.map(|on| poll(&dev, h, on, OPTS) == Polled::Waiting);
    for (id, cuts) in [
        (Id::LitDeferredNoSun, [true; 3]),
        (Id::LitDeferredNoSoft, [true; 3]),
        (Id::LitDeferred, [false, false, true]),
        (Id::Lit, [false; 3]),
        (Id::Water, [false; 3]),
    ] {
        let h = stock(&dev, id);
        assert_eq!(has(h), cuts, "{id:?}");
        assert_eq!(poll(&dev, h, Surfaces::Any, OPTS), Polled::Unasked, "{id:?}: the whole one is no cut");
        assert!(free(&dev, h));
    }
    assert_eq!(has(7), [false; 3], "no such program");
    fresh();
}

#[test]
fn a_cut_that_does_not_build_is_said_and_not_tried_again() {
    let _g = as_game();
    fresh();
    let dev = FakeDevice::new(923);
    let whole = stock(&dev, Id::LitDeferredNoSun);
    let by = Picky { refuse: vec!["CX_NO_RAIN 1"], ..Picky::default() };
    let refused = |why: &str| Polled::Refused(Refusal { why: why.into(), units: false });
    for on in [Surfaces::Dry, Surfaces::Rain] {
        assert_eq!(poll(&dev, whole, on, OPTS), Polled::Waiting);
    }
    assert_eq!(settle(&by), 2);
    for _ in 0..2 {
        let why = "AlloyRenderer: the Vulkan LitDeferredNoSun Dry program did not compile -- no CX_NO_RAIN 1";
        assert_eq!(poll(&dev, whole, Surfaces::Dry, OPTS), refused(why));
    }
    dev.refuse("vk LitDeferredNoSun Rain fs", Refused::BadArg);
    assert_eq!(poll(&dev, whole, Surfaces::Rain, OPTS), refused(""), "the device has said why");
    assert_eq!((settle(&by), dev.live("shader")), (0, 2), "the whole one draws on");
    assert!(free(&dev, whole));
}

#[test]
fn a_job_whose_program_is_gone_leaves_nothing() {
    let _g = as_game();
    fresh();
    let dev = FakeDevice::new(924);
    // freed while it waits: it is not compiled
    let whole = stock(&dev, Id::LitDeferred);
    assert_eq!(poll(&dev, whole, Surfaces::Snow, OPTS), Polled::Waiting);
    assert!(free(&dev, whole));
    let by = Picky::default();
    assert_eq!((settle(&by), by.asked.borrow().len()), (1, 0));
    // ... and while it compiles, another program in its place by then: that one has its own to ask for
    let whole = stock(&dev, Id::LitDeferred);
    let next = core::cell::Cell::new(0);
    assert_eq!(poll(&dev, whole, Surfaces::Snow, OPTS), Polled::Waiting);
    let again = || {
        if free(&dev, whole) {
            next.set(stock(&dev, Id::LitDeferred));
        }
    };
    assert_eq!(settle(&keeps(&again)), 1);
    assert_eq!(next.get() as u32, whole as u32, "its place");
    assert_eq!(poll(&dev, next.get(), Surfaces::Snow, OPTS), Polled::Waiting, "no cut of the one before it");
    assert!(free(&dev, next.get()));
    fresh();
}

#[test]
fn a_server_s_pair_is_cut_from_its_own_text() {
    let _g = as_game();
    fresh();
    let (dev, by) = (FakeDevice::new(925), keeps(&|| ()));
    let pair = content::tests::hold(12, "A");
    let made = |v| {
        assert_eq!(content::poll(Some(&dev), pair, v, "", OPTS, false), Polled::Waiting);
        settle(&by);
        let Polled::Ready(h) = content::poll(Some(&dev), pair, v, "", OPTS, false) else { panic!("it is compiled") };
        h
    };
    let (twin, fore) = (made(pairs::Variant::DeferredNoSun), made(pairs::Variant::Forward));
    assert_eq!(poll(&dev, fore, Surfaces::Dry, OPTS), Polled::Unasked, "it does not fill the G-buffer");
    assert_eq!(poll(&dev, twin, Surfaces::Snow, OPTS), Polled::Waiting);
    // the pair is given back, as at an area change: its programs and their cuts are their holder's
    content::release(pair);
    settle(&by);
    let (name, text) = by.0.borrow().last().cloned().unwrap();
    assert_eq!(name, "vk content 12 DeferredNoSun Snow fs");
    assert!(text.contains("#define CX_NO_RAIN 1\n") && !text.contains("CX_NO_SNOW") && text.contains("// A\n"));
    let Polled::Ready(cut) = poll(&dev, twin, Surfaces::Snow, OPTS) else { panic!("it is compiled") };
    assert_eq!(with(&dev, cut, |v| v.writes), Some(WRITES_REFLECTION));
    for h in [twin, fore, cut] {
        assert!(free(&dev, h));
    }
}
