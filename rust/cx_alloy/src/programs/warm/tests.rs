//! What the warm-up lists, that its stages are the ones a load compiles, and its two steps over a cache and a device that
//! only count.

use alloc::vec;

use super::super::slots::tests::Picky;
#[cfg(not(miri))]
use cx_core::alloy::shader::source::get;
use super::*;
use crate::{PASS_CULL, PASS_GUI, PASS_POST_AUX, as_game, cull, post_aux};

const ALL: Caps = Caps { wave: true, mesh: true, invocations: 256, packed: true, device: DeviceOpts { scalar_blocks: false } };
const NONE: Caps = Caps { wave: false, mesh: false, invocations: 128, packed: false, device: DeviceOpts { scalar_blocks: false } };

/// Oracle: the tables counted by hand (a program that is none and the hosted stage left out), and what each device lacks.
/// Not under Miri, which takes minutes over the tables' places; nothing here is unsafe.
#[cfg(not(miri))]
#[test]
fn the_list_is_the_tables() {
    let (all, none) = (list(&ALL), list(&NONE));
    let count = |l: &[Entry]| {
        let of = |f: fn(&Entry) -> bool| l.iter().filter(|e| f(e)).count();
        (of(|e| matches!(e, Entry::Program(_))), of(|e| matches!(e, Entry::Dispatch(..))), of(|e| matches!(e, Entry::Slot(_))))
    };
    assert_eq!(count(&all), (56, 71, 42));
    let names: Vec<String> = none.iter().map(Entry::name).collect();
    let left: Vec<String> = all.iter().map(Entry::name).filter(|n| !names.contains(n)).collect();
    assert_eq!(left, [
        "RainMesh",
        "SnowMesh",
        "vk deferred walk with wave lockstep",
        "vk deferred film with wave lockstep",
        "vk oit foliage light (wave)",
    ]);
    assert!(!all.contains(&Entry::Program(Id::ContentLit)));
    assert!(all.iter().all(|e| !matches!(e, Entry::Slot(s) if s.label == "fbpost")));
}

/// A shipped program is at fault for a line every player's log would carry, though its stages compile; any other line only
/// comes ahead of why a build failed.
#[cfg(not(miri))]
#[test]
fn a_shipped_program_answers_for_what_it_says() {
    struct Refusing;
    impl Compiler for Refusing {
        fn compile(&self, _: &str, _: &str, _: ShaderKind) -> Result<Vec<u8>, String> {
            Err("no".into())
        }
    }
    let mut all = shipped(&ALL, &Sizes::new());
    let depth = all.iter_mut().find(|p| p.name == "Depth").expect("a program of the table");
    depth.said.push((false, "no such file".into()));
    assert_eq!(depth.build(&Asked::default()), Ok(()));
    assert_eq!(depth.build(&Refusing), Err("no such file\ndid not compile -- no".into()));
    depth.said.push((true, "over budget".into()));
    assert_eq!(depth.build(&Asked::default()), Err("over budget".into()));
}

/// Not under Miri, as [`the_list_is_the_tables`].
#[cfg(not(miri))]
#[test]
fn a_dispatch_is_listed_at_what_its_pass_asks() {
    let at = |caps: &Caps, label| {
        let l = list(caps);
        l.iter().find_map(|e| matches!(e, Entry::Dispatch(d, _) if d.label == label).then_some(*e)).map(|e| match e {
            Entry::Dispatch(_, at) => at,
            _ => At::default(),
        })
    };
    for label in ["vk hdr space bracket", "vk oit resolve compute", "vk ssr dry scan", "bloom compute"] {
        assert_eq!(at(&ALL, label), Some(At { side: 16, wave: true, packed: true }), "{label}");
        assert_eq!(at(&NONE, label), Some(At { side: 8, wave: false, packed: false }), "{label}");
    }
    assert_eq!(at(&ALL, "vk deferred walk").map(|a| (a.side, a.wave)), Some((0, true)));
}

struct CountedState {
    /// Stages compiled and held, by text and kind.
    made: Vec<Stage>,
    pipes: Vec<usize>,
    taken: usize,
    merged: u32,
}

/// A cache that refuses `refuse`, and a device.
struct Counted {
    refuse: &'static str,
    seeded: bool,
    state: SpinMutex<CountedState>,
}

impl Counted {
    fn new(refuse: &'static str, seeded: bool) -> Self {
        let state = CountedState { made: vec![], pipes: vec![], taken: 0, merged: 0 };
        Self { refuse, seeded, state: SpinMutex::new(state) }
    }

    fn made(&self) -> usize {
        self.state.lock().made.len()
    }
}

impl Modules for Counted {
    fn missing(&self, stages: &[Stage]) -> Vec<bool> {
        stages.iter().map(|s| self.held(s).is_none()).collect()
    }

    fn make(&self, s: &Stage) {
        if self.refuse.is_empty() || !s.text.contains(self.refuse) {
            self.state.lock().made.push(s.clone());
        }
    }

    fn held(&self, s: &Stage) -> Option<Vec<u8>> {
        self.state.lock().made.iter().any(|m| (&m.text, m.kind) == (&s.text, s.kind)).then(|| vec![1])
    }
}

impl Pipes for Counted {
    fn seeded(&self) -> bool {
        self.seeded
    }

    fn begin(&self, modules: &[&[u8]]) {
        self.state.lock().pipes.push(modules.len());
    }

    fn run(&self) -> bool {
        let mut s = self.state.lock();
        s.taken += 1;
        s.taken <= s.pipes[0]
    }

    fn merge(&self) {
        self.state.lock().merged += 1;
    }
}

/// Six of the list, by their places: Miri runs these, and takes minutes over the whole table or a lit program.
fn few() -> Vec<Entry> {
    let dispatch = |pass, slot| Entry::Dispatch(dispatches::find(pass, u32::from(slot)).unwrap(), ALL.at(pass, slot));
    let slot = |pass, slot| Entry::Slot(slots::find(pass, u32::from(slot)).unwrap());
    let few = vec![
        Entry::Program(Id::IdView),
        dispatch(PASS_HDR_SPACE, SLOT_SPACE),
        dispatch(PASS_CULL, cull::SLOT_HIZ),
        slot(PASS_POST_AUX, post_aux::SLOT_MOVIE),
        // the model view's solve and the theme's transition
        slot(PASS_GUI, 1),
        slot(PASS_GUI, 2),
    ];
    if cfg!(not(miri)) {
        let all = list(&ALL);
        assert!(few.iter().all(|e| all.contains(e)));
    }
    few
}

fn pieces(of: &[Entry]) -> Vec<Piece> {
    of.iter().filter_map(|e| read(*e, true, &Sizes::new(), &mut Empty, &mut Mute).ok()).collect()
}

fn run<'a>(modules: &'a dyn Modules, going: &'a (dyn Fn() -> bool + Sync)) -> Run<'a> {
    Run { cpus: 4, device: ALL.device, sizes: Sizes::new(), modules, going }
}

#[test]
fn a_stage_two_programs_share_is_compiled_once_and_a_held_one_never() {
    let (few, told) = (few(), core::cell::Cell::new(0));
    assert_eq!(few.len(), 6);
    let tell = || told.set(told.get() + 1);
    let with = Counted::new("", false);
    let (all, fresh) = run(&with, &|| true).compile(&pieces(&few), &tell);
    // two compute stages, and four pairs of which two share the full-screen vertex stage
    assert_eq!((all.len(), with.made(), told.get(), fresh.len()), (10, 9, 1, 9));
    let (_, again) = run(&with, &|| true).compile(&pieces(&few), &tell);
    assert_eq!((with.made(), told.get()), (9, 1), "all is held: nothing is compiled and nothing said");
    assert!(again.is_empty());
    pipelines(&all, &again, 4, &with, &with);
    let s = with.state.lock();
    assert_eq!((&s.pipes[..], s.merged), (&[2][..], 1), "a pipeline for each compute stage");
    assert!(s.taken > 2, "run until none was left");
}

#[test]
fn a_refused_stage_leaves_the_others_and_has_no_pipeline() {
    let with = Counted::new("CX_HDRSPACE_GROUP", false);
    let (all, fresh) = run(&with, &|| true).compile(&pieces(&few()), &|| {});
    assert_eq!((all.len(), with.made()), (10, 8));
    pipelines(&all, &fresh, 4, &with, &with);
    assert_eq!(with.state.lock().pipes, [1]);
}

/// The pipeline cache's file outlives an update of CX, which changes shaders the driver then has no pipeline of.
#[test]
fn a_seeded_cache_is_given_the_pipelines_of_what_was_compiled_and_no_other() {
    let with = Counted::new("", true);
    let (all, fresh) = run(&with, &|| true).compile(&pieces(&few()), &|| {});
    pipelines(&all, &Marks::new(), 4, &with, &with);
    let begun = with.state.lock().pipes.len();
    assert_eq!(begun, 0, "every module was held, so the driver has its pipeline");
    let changed: Marks = all.iter().filter(|s| s.is_compute()).map(Stage::mark).take(1).collect();
    assert!(changed.is_subset(&fresh));
    pipelines(&all, &changed, 4, &with, &with);
    assert_eq!(with.state.lock().pipes, [1]);
}

#[test]
fn a_run_told_to_end_compiles_nothing_more() {
    let with = Counted::new("", false);
    assert!(run(&with, &|| false).compile(&pieces(&few()), &|| {}).0.is_empty());
    let n = core::sync::atomic::AtomicUsize::new(0);
    // the translations go ahead, and one compile
    let going = || n.fetch_add(1, core::sync::atomic::Ordering::AcqRel) < 7;
    Run { cpus: 1, ..run(&with, &going) }.compile(&pieces(&few()), &|| {});
    assert!(with.made() <= 1);
}

#[test]
fn the_early_step_is_queued_once_a_device_behind_what_is_asked_for() {
    let _g = as_game();
    worker::stop();
    forget();
    let waits = |n| assert_eq!(worker::waiting(Rank::Warm), n);
    queue(7, NONE, 2);
    queue(7, NONE, 2);
    waits(1);
    queue(8, NONE, 2);
    waits(2);
    worker::end_warm();
    waits(0);
    queue(8, NONE, 2);
    waits(0);
    forget();
    queue(8, NONE, 2);
    waits(1);
    worker::stop();
    waits(0);
    forget();
    assert!(!worker::step(&Picky::default()));
}

/// Oracle: an override that says who it is, a job counted in its queue, and the one line the override of the lit stage
/// earns. Not under Miri: it translates every program.
#[cfg(not(miri))]
#[test]
fn the_second_step_ends_the_first_and_takes_the_chains_texts_unsaid() {
    const MARK: &str = "// a server's own";
    const LIT: &[u8] = b"#version 460 core\nuniform vec3 uAreaAmbient;\nvoid main() { }\n";
    let depth = [&get("cx_spd_c.glsl", &mut Mute), MARK, "\n"].concat();
    let _g = chain::tests::alone();
    chain::tests::hold(&[("cx_spd_c", depth.into_bytes().leak()), ("cx_ownlit_fs", LIT)]);
    worker::stop();
    forget();
    chain::tests::said();
    let with = Counted::new("", false);
    queue(7, NONE, 2);
    assert_eq!(worker::waiting(Rank::Warm), 1);
    over_chain(8, &NONE, 2, &with, &|| {}, &with);
    assert_eq!(worker::waiting(Rank::Warm), 0, "the early step is over");
    assert!(with.state.lock().made.iter().any(|s| s.text.contains(MARK)), "the shipped text was compiled in its place");
    queue(8, NONE, 2);
    assert_eq!(worker::waiting(Rank::Warm), 0, "a window made anew on the device has nothing left to warm");
    // where a text came from is said as it is read, which is once an edge; the rest is its load's
    let said = chain::tests::said();
    assert!(said.len() == 2 && said.iter().all(|l| l.contains(".shd from resman")), "{said:?}");
    let (dev, ask) = (crate::fake::FakeDevice::new(1), graphics::Ask { embedded: false, no_fallback: false });
    for id in [Id::Lit, Id::LitDeferred] {
        graphics::get(Some(&dev), key(id), ask, 0, NONE.device, &Picky::default());
    }
    let refused = |l: &&String| l.contains("reads a uniform block's terms outside the block");
    assert_eq!(chain::tests::said().iter().filter(refused).count(), 1);
    forget();
}

/// Oracle: an override that says who it is, held by the chain when the world is read and gone when it is compiled. Not under
/// Miri: it translates every program.
#[cfg(not(miri))]
#[test]
fn a_chain_change_has_the_worker_compile_the_worlds_programs_as_it_left_them() {
    const MARK: &str = "const float SERVERS_OWN = 1.0;";
    let water = [&get("cx_water_fs.glsl", &mut Mute), "\n", MARK, "\n"].concat();
    let _g = chain::tests::alone();
    chain::tests::hold(&[("cx_water_fs", water.into_bytes().leak())]);
    worker::stop();
    assert!(!world_runs());
    let world = World::read(NONE.device, 2);
    assert!(world_runs(), "their loads are to wait");
    chain::tests::hold(&[]);
    let with = Counted::new("", false);
    world.over(&with, &|| {});
    let made = |id: &str| with.state.lock().made.iter().filter(|s| s.text.contains(id)).count();
    assert_eq!(made(MARK), 1);
    drop(world);
    assert!(!world_runs());
    worker::push(Box::new(World::read(NONE.device, 2)), Rank::First);
    assert!(world_runs());
    worker::stop();
    assert!(!world_runs(), "a job dropped with its device is not waited for");
}

/// The early step leaves nothing for the second to compile, so what it compiled has to reach the second by its marks or
/// no pipeline is made of it. Not under Miri: it translates every program.
#[cfg(not(miri))]
#[test]
fn the_second_step_makes_the_pipelines_of_what_the_early_one_compiled() {
    let _g = chain::tests::alone();
    chain::tests::hold(&[]);
    worker::stop();
    forget();
    let with = Counted::new("", true);
    let fresh = Early { caps: NONE, cpus: 2, sizes: chain::sizes() }.over(&with, &|| {});
    let made = with.made();
    WARM.lock().fresh = fresh;
    over_chain(9, &NONE, 2, &with, &|| {}, &with);
    assert_eq!(with.made(), made, "the second step compiled what the early one had");
    assert!(with.state.lock().pipes.first().is_some_and(|n| *n > 0));
    // the marks are spent
    over_chain(9, &NONE, 2, &with, &|| {}, &with);
    assert_eq!(with.state.lock().pipes.len(), 1);
    forget();
}

/// A read off the game's thread is said once a session, so the early step's own thread must not use it up. Not under Miri:
/// it translates every program, and threads have one id there.
#[cfg(not(miri))]
#[test]
fn the_early_step_reads_no_override_and_says_nothing_of_its_thread() {
    let _g = as_game();
    chain::take_told();
    let with = Counted::new("", false);
    let early = Early { caps: ALL, cpus: 2, sizes: Sizes::new() };
    std::thread::scope(|s| s.spawn(|| early.over(&with, &|| {})).join().unwrap());
    assert!(with.made() > 0);
    assert!(!chain::take_told());
}

/// What a load compiles, by its own path over a fake device, is what the warm-up wrote down for it. Not under Miri: it
/// translates every program.
#[cfg(not(miri))]
#[test]
fn the_stages_are_those_the_loads_compile() {
    let _g = as_game();
    struct Kept(RefCell<Vec<(String, u8)>>);
    impl Compiler for Kept {
        fn compile(&self, text: &str, name: &str, kind: ShaderKind) -> Result<Vec<u8>, String> {
            self.0.borrow_mut().push((text.into(), kind as u8));
            Picky::default().compile(text, name, kind)
        }
    }
    for caps in [ALL, NONE] {
        let (sizes, all) = (chain::sizes(), list(&caps));
        let of = |e| {
            let p = read(e, false, &sizes, &mut Empty, &mut Mute).unwrap_or_else(|why| panic!("{} has no text: {why}", e.name()));
            let s = p.stages(&sizes, caps.device);
            assert!(!s.is_empty(), "{} has no stage", e.name());
            s.into_iter().map(|s| (s.text, s.kind)).collect::<Vec<_>>()
        };
        let (dev, mut seen) = (crate::fake::FakeDevice::new(1), 0);
        let mut same = |e, load: &dyn Fn(&Kept)| {
            let kept = Kept(RefCell::default());
            load(&kept);
            assert_eq!(kept.0.into_inner(), of(e), "{}", e.name());
            seen += 1;
        };
        // a program's text is the same on every device
        for id in IDS.into_iter().filter(|id| caps.wave && all.contains(&Entry::Program(*id))) {
            same(Entry::Program(id), &|with| {
                let ask = graphics::Ask { embedded: false, no_fallback: true };
                graphics::get(Some(&dev), key(id), ask, 0, caps.device, with);
            });
        }
        for (pass, slot) in (0..=u8::MAX).flat_map(|p| (0..64).map(move |s| (p, s))) {
            let Some(d) = dispatches::find(pass, slot.into()) else { continue };
            let e = Entry::Dispatch(d, caps.at(pass, slot));
            if all.contains(&e) {
                same(e, &|with| {
                    dispatches::load(Some(&dev), (pass, slot.into()), caps.at(pass, slot), true, caps.device, with);
                });
            }
        }
        let asked = |e: &&Entry| matches!(e, Entry::Dispatch(..)) || caps.wave && matches!(e, Entry::Program(_));
        assert_eq!(seen, all.iter().filter(asked).count());
    }
}