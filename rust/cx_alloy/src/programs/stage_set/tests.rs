//! Sets over the fake device, whose compute pipelines are built when a test says so, the queue stepped by hand: what is asked
//! for when, that a set comes whole or not at all, and that nothing of one is left behind.

use alloc::vec;
use core::sync::atomic::{AtomicUsize, Ordering};

use cx_vk::types::ShaderKind;

use super::super::stage_pass::tests::Bare;
use super::*;
use crate::as_game;
use crate::fake::FakeDevice;

const BODY: &str = "#version 460 core\nlayout(local_size_x = 4) in;\nvoid main() { }\n";
const PASSES: [(&str, &str); 3] = [("a", "pass a"), ("b", "pass b"), ("c", "pass c")];

/// [`Bare`], and how often it was asked.
#[derive(Default)]
struct Counted(Bare, AtomicUsize);

impl Compiler for Counted {
    fn compile(&self, text: &str, name: &str, kind: ShaderKind) -> Result<Vec<u8>, String> {
        self.1.fetch_add(1, Ordering::Relaxed);
        self.0.compile(text, name, kind)
    }
}

/// A compiler that refuses every text that holds `refuse`, and what a set is compiled with by it.
fn by(refuse: Option<&'static str>) -> (&'static Counted, By) {
    let with: &'static Counted = Box::leak(Box::new(Counted(Bare { refuse, ..Bare::default() }, AtomicUsize::new(0))));
    (with, By { device: DeviceOpts::default(), cpus: 1, with })
}

fn asked(with: &Counted) -> usize {
    with.1.load(Ordering::Relaxed)
}

fn fresh() -> FakeDevice {
    worker::stop();
    clear();
    FakeDevice::new(913)
}

fn settle() -> usize {
    core::iter::from_fn(|| worker::step(&Bare::default()).then_some(())).count()
}

/// The labels asked for ahead since the last look.
fn ahead(dev: &FakeDevice) -> Vec<String> {
    core::mem::take(&mut dev.s.borrow_mut().ahead)
}

/// The pipelines of the passes taken, dropped.
fn take_all(dev: &FakeDevice, set: Set) -> usize {
    let taken = (0..).map_while(|at| take(set, at));
    taken
        .map(|m| match m {
            Made::Pass(m) => dev.drop_pipeline(m.pipe),
            Made::Sky(h, _) => assert!(graphics::free(dev, h)),
        })
        .count()
}

/// A set of one part, whose next text is this one.
fn holds(by: By, of: Of, text: Text, left: u32) -> Set {
    hold(vec![Part { left, text: Some(text), ..Part::new(of, "pass a".into()) }], "", by)
}

#[test]
fn a_set_is_ready_when_all_of_it_is_made() {
    let _g = as_game();
    let (dev, (with, by)) = (fresh(), by(None));
    let set = passes(PASSES.into_iter(), "", by);
    // a text a frame, and the worker has them with the last
    for queued in [0, 0, 1, 1] {
        assert_eq!(poll(&dev, set, false), Polled::Waiting);
        assert_eq!(worker::waiting(Rank::First), queued);
    }
    assert_eq!((settle(), asked(with)), (1, 3));
    // the device's workers are given all three before any is there
    PASSES.iter().for_each(|p| dev.refuse(p.1, Refusal::NotYet));
    assert_eq!(poll(&dev, set, false), Polled::Waiting);
    assert_eq!(ahead(&dev), ["pass a", "pass b", "pass c"]);
    // two are built, the second not: the set waits, and asks for no more than it waits for
    dev.s.borrow_mut().refuse.retain(|r| r.0 == "pass b");
    for left in [&["pass a", "pass b"][..], &["pass b"]] {
        assert_eq!(poll(&dev, set, false), Polled::Waiting);
        assert_eq!(ahead(&dev), left);
    }
    dev.s.borrow_mut().refuse.clear();
    assert_eq!([poll(&dev, set, false), poll(&dev, set, false)], [Polled::Ready; 2]);
    assert_eq!((dev.live("pipeline"), asked(with), settle()), (3, 3, 0));
    assert_eq!(take_all(&dev, set), 3);
    release(&dev, set);
    assert_eq!(poll(&dev, set, false), Polled::Unasked);
}

#[test]
fn a_set_says_whether_what_it_lacks_is_being_built() {
    let _g = as_game();
    let (dev, (with, by)) = (fresh(), by(None));
    let set = passes(PASSES.into_iter(), "", by);
    poll(&dev, set, true);
    settle();
    // the first was refused for now, the second is with a worker, the third is there
    dev.refuse("pass a", Refusal::Later);
    dev.refuse("pass b", Refusal::NotYet);
    assert_eq!((poll(&dev, set, true), ahead(&dev).len()), (Polled::Waiting, 3));
    assert_eq!((poll(&dev, set, true), ahead(&dev)), (Polled::Waiting, vec!["pass a".into(), "pass b".into()]));
    dev.s.borrow_mut().refuse.pop();
    // the first alone is left: it is asked for each time, which has the device try it again
    for left in [&["pass a", "pass b"][..], &["pass a"]] {
        assert_eq!(poll(&dev, set, true), Polled::Later);
        assert_eq!(ahead(&dev), left);
    }
    dev.s.borrow_mut().refuse.clear();
    assert_eq!((poll(&dev, set, true), dev.live("pipeline"), asked(with)), (Polled::Ready, 3, 3));
    release(&dev, set);
}

#[test]
fn a_frame_nobody_sees_reads_every_text() {
    let _g = as_game();
    let (dev, (_, by)) = (fresh(), by(None));
    let set = passes(PASSES.into_iter(), "", by);
    assert_eq!((poll(&dev, set, true), settle()), (Polled::Waiting, 1));
    assert_eq!(poll(&dev, set, true), Polled::Ready);
    // dropped untaken: nothing is left on the device
    release(&dev, set);
    assert_eq!(dev.live("pipeline"), 0);
}

#[test]
fn a_refused_part_leaves_nothing_of_the_set() {
    let _g = as_game();
    let (dev, (with, by)) = (fresh(), by(None));
    let set = passes(PASSES.into_iter(), "", by);
    poll(&dev, set, true);
    settle();
    dev.refuse("pass b", Refusal::BadArg);
    assert_eq!([poll(&dev, set, true), poll(&dev, set, true)], [Polled::Refused; 2], "a refusal is not a build that is coming");
    assert_eq!((dev.live("pipeline"), settle(), asked(with)), (0, 0, 3));
    release(&dev, set);
}

#[test]
fn a_text_that_does_not_compile_refuses_the_set() {
    let _g = as_game();
    let (dev, (_, by)) = (fresh(), by(Some("void main")));
    let set = passes(PASSES.into_iter(), "", by);
    assert_eq!((poll(&dev, set, true), settle()), (Polled::Waiting, 1));
    assert_eq!((poll(&dev, set, true), ahead(&dev).len()), (Polled::Refused, 0));
    release(&dev, set);
}

#[test]
fn a_lost_override_gives_way_to_the_shipped_wrapper() {
    let _g = as_game();
    for (refuse, asks) in [(Some("// OVER"), 1), (None, 2)] {
        let (dev, (with, by)) = (fresh(), by(refuse));
        let set = holds(by, Of::Pass("a".into()), Text::Pass(true, [BODY, "// OVER\n"].concat()), 1);
        assert_eq!((poll(&dev, set, false), settle()), (Polled::Waiting, 1));
        if refuse.is_none() {
            // it compiles, and the device refuses it
            dev.refuse("pass a", Refusal::BadArg);
        }
        assert_eq!(poll(&dev, set, false), Polled::Waiting, "the shipped text is on its way");
        dev.s.borrow_mut().refuse.clear();
        assert_eq!((settle(), asked(with)), (1, 2));
        assert_eq!((poll(&dev, set, false), ahead(&dev).len()), (Polled::Ready, asks));
        assert_eq!(take_all(&dev, set), 1);
        release(&dev, set);
    }
}

#[test]
fn a_dropped_set_is_not_compiled() {
    let _g = as_game();
    let (dev, (with, by)) = (fresh(), by(None));
    let sets = [0; 2].map(|_| passes(PASSES.into_iter(), "", by));
    sets.iter().for_each(|&s| assert_eq!(poll(&dev, s, true), Polled::Waiting));
    release(&dev, sets[0]);
    assert_eq!((settle(), asked(with)), (2, 3));
    assert_eq!(sets.map(|s| poll(&dev, s, true)), [Polled::Unasked, Polled::Ready]);
    release(&dev, sets[1]);
    // the device goes: so does every set
    let set = passes(PASSES.into_iter(), "", by);
    poll(&dev, set, true);
    crate::leave_device();
    assert_eq!((settle(), poll(&dev, set, true)), (0, Polled::Unasked));
}

#[test]
fn what_a_job_cut_short_left_is_queued_again() {
    let _g = as_game();
    let (dev, (with, by)) = (fresh(), by(None));
    let set = passes(PASSES.into_iter(), "", by);
    poll(&dev, set, true);
    worker::stop();
    let texts = PASSES.map(|p| Some(Text::Pass(false, [BODY, "// ", p.0].concat())));
    let work = texts.into_iter().enumerate().map(|(at, text)| Work { at, label: PASSES[at].1.into(), text, built: None });
    Build { of: set, work: work.collect(), images: String::new(), by }.over(&|| asked(with) == 0);
    assert_eq!(asked(with), 1);
    assert_eq!((poll(&dev, set, true), settle(), asked(with)), (Polled::Waiting, 1, 3));
    assert_eq!(poll(&dev, set, true), Polled::Ready);
    release(&dev, set);
}

#[test]
fn a_sky_is_a_program_with_its_parameters() {
    let _g = as_game();
    let (dev, (_, by)) = (fresh(), by(None));
    let of = || Of::Sky { vs: String::new(), fs: "s".into(), native: (false, true), cover: true };
    let fs = "#version 460 core\nout vec4 o;\nvoid main() { o = vec4(1.0); }\n";
    let sky = Sky { vs: "#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n".into(), fs: fs.into(), ..Sky::default() };
    let set = holds(by, of(), Text::Sky(sky.clone()), 0);
    assert_eq!((poll(&dev, set, false), settle()), (Polled::Waiting, 1));
    assert_eq!((poll(&dev, set, false), dev.live("shader")), (Polled::Ready, 2));
    let Some(Made::Sky(h, params)) = take(set, 0) else { panic!("it is made") };
    assert!(params.is_empty() && take(set, 0).is_none());
    release(&dev, set);
    assert!(graphics::free(&dev, h));
    // a half that cannot run has no program
    let set = holds(by, of(), Text::Sky(Sky { refused: Some("why".into()), ..sky }), 0);
    poll(&dev, set, false);
    settle();
    assert_eq!((poll(&dev, set, false), dev.live("shader")), (Polled::Refused, 0));
    release(&dev, set);
}
