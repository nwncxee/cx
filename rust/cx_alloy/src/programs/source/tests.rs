use std::string::ToString;
use std::vec;

use cx_host::runtime::log::set_global_log;

use super::*;
use crate::TEST_SERIAL;

/// The serial lock, and a chain that holds nothing and no thread has claimed once the test is over: the reader stays
/// registered for the process, so what the fake shim still held would be spliced into the programs another module's test
/// loads.
pub(in crate::programs) struct Alone {
    _held: std::sync::MutexGuard<'static, ()>,
}

pub(in crate::programs) fn alone() -> Alone {
    Alone { _held: TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner()) }
}

impl Drop for Alone {
    fn drop(&mut self) {
        set_global_log(None, 0);
        shim(0, &[]);
        edge();
        set_stub(false);
        let mut s = CHAIN.lock();
        (s.thread, s.told) = (0, false);
    }
}

/// What the fake shim says and holds, and what it was asked, in order.
struct ShimState {
    says: u32,
    edge: i64,
    holds: Vec<(&'static str, &'static [u8])>,
    asked: Vec<String>,
}

static SHIM: SpinMutex<ShimState> = SpinMutex::new(ShimState { says: 0, edge: 0, holds: Vec::new(), asked: Vec::new() });

unsafe extern "C" fn read(kind: u32, name: *const u8, len: usize, _quiet: u8, reply: *mut Reply, edge: *mut i64) -> u32 {
    let name = String::from_utf8(unsafe { core::slice::from_raw_parts(name, len) }.to_vec()).unwrap();
    // held by nobody during a read, or an edge raised from inside one would wait for ever
    drop(CHAIN.try_lock().expect("no lock is held across the callback"));
    let mut s = SHIM.lock();
    if kind != KIND_STATE {
        let how = match kind {
            KIND_LOOK => "look ",
            KIND_FRESH => "fresh ",
            KIND_ENGINE => "engine ",
            KIND_WINNER => "winner ",
            _ => "",
        };
        s.asked.push([how, &name].concat());
        let held = s.holds.iter().find(|(r, _)| *r == name).map(|(_, b)| b.to_vec()).filter(|_| kind != KIND_FRESH);
        unsafe { (*reply).0 = held };
    }
    unsafe { edge.write(s.edge) };
    s.says
}

fn shim(says: u32, holds: &[(&'static str, &'static [u8])]) {
    *SHIM.lock() = ShimState { says, edge: 0, holds: holds.to_vec(), asked: Vec::new() };
}

/// A chain, kept and answering any thread, that holds `holds`; the caller has [`alone`].
pub(in crate::programs) fn hold(holds: &[(&'static str, &'static [u8])]) {
    drop(fresh());
    CHAIN.lock().lit = None;
    shim(SAYS_KEEP, holds);
}

/// Who listens to the log, and what it heard.
struct SaidState(u64, Vec<String>);

static SAID: SpinMutex<SaidState> = SpinMutex::new(SaidState(0, Vec::new()));

unsafe extern "C" fn say(_: usize, _: u8, line: *const u8, len: usize) {
    let line = unsafe { core::slice::from_raw_parts(line, len) };
    let mut s = SAID.lock();
    if s.0 == current_thread_id() {
        s.1.push(String::from_utf8_lossy(line).into());
    }
}

/// What this thread told the log since the last call, from the first one on; the caller has [`alone`]. The log is the
/// process's, and tests that do not hold the serial lock write to it meanwhile.
pub(in crate::programs) fn said() -> Vec<String> {
    let mut s = SAID.lock();
    s.0 = current_thread_id();
    set_global_log(Some(say), 0);
    core::mem::take(&mut s.1)
}

fn asked() -> Vec<String> {
    core::mem::take(&mut SHIM.lock().asked)
}

/// A chain on this thread with nothing kept.
fn fresh() -> Live {
    set_reader(read);
    let mut s = CHAIN.lock();
    s.thread = 0;
    s.told = false;
    s.kept.clear();
    s.engine.clear();
    s.engine_edge = i64::MIN;
    drop(s);
    Live::open(true).expect("a reader is registered")
}

fn text(t: &str) -> Lookup {
    Lookup::Text(t.to_string())
}

#[test]
fn an_answer_is_kept_until_an_edge() {
    let _g = alone();
    let mut live = fresh();
    shim(SAYS_KEEP, &[("cx_a", b"one")]);
    assert_eq!((live.shd("cx_a"), live.shd("CX_A"), live.shd("cx_none"), live.shd("cx_none")),
               (text("one"), text("one"), Lookup::Absent, Lookup::Absent));
    assert_eq!(asked(), ["cx_a", "cx_none"], "an absent one is kept too");
    shim(SAYS_KEEP, &[("cx_a", b"two")]);
    assert_eq!(live.shd("cx_a"), text("one"));
    edge();
    assert_eq!(live.shd("cx_a"), text("two"));
}

#[test]
fn nothing_is_kept_or_answered_from_store_while_the_shim_says_so() {
    let _g = alone();
    let mut live = fresh();
    shim(SAYS_KEEP, &[("cx_a", b"kept")]);
    live.shd("cx_a");
    shim(0, &[("cx_a", b"stood in")]);
    assert_eq!((live.shd("cx_a"), live.shd("cx_a")), (text("stood in"), text("stood in")));
    assert_eq!(asked(), ["cx_a", "cx_a"]);
    shim(SAYS_KEEP, &[]);
    assert_eq!(live.shd("cx_a"), text("kept"), "a stand-in does not replace what was kept");
}

#[test]
fn a_failed_read_is_tried_again() {
    let _g = alone();
    let mut live = fresh();
    shim(SAYS_KEEP | SAYS_RETRY, &[("cx_b", b"b")]);
    assert_eq!((live.shd("cx_a"), live.shd("cx_b")), (Lookup::TryAgain, text("b")));
    shim(SAYS_KEEP, &[("cx_a", b"back")]);
    assert_eq!((live.shd("cx_a"), live.shd("cx_b")), (text("back"), Lookup::Absent));
}

#[test]
fn a_module_is_not_text_and_the_look_has_its_own_reader() {
    let _g = alone();
    let mut live = fresh();
    shim(SAYS_KEEP, &[("cx_a", &[3, 2, 0x23, 7]), ("cx_silhouette", b"worn"), ("cx_b", b"b")]);
    assert_eq!((live.shd("cx_a"), live.library("cx_a")), (Lookup::Module, None));
    assert_eq!((live.library("cx_silhouette").as_deref(), live.library("cx_b").as_deref()), (Some("worn"), Some("b")));
    assert_eq!(asked(), ["cx_a", "look cx_silhouette", "cx_b"]);
}

/// Miri's host layer gives every thread one id.
#[cfg(not(miri))]
#[test]
fn only_the_claimed_thread_reads() {
    let _g = alone();
    drop(fresh());
    shim(SAYS_KEEP, &[("cx_a", b"a")]);
    let elsewhere = || std::thread::spawn(|| with_chain(true, |c| c.shd("cx_a"))).join().unwrap();
    assert_eq!(elsewhere(), text("a"), "nobody has claimed it yet");
    assert!(!take_told());
    claim_game_thread();
    asked();
    assert_eq!(elsewhere(), Lookup::Absent);
    assert_eq!(asked(), vec![String::new(); 0], "and the shim was not asked");
    assert!(take_told(), "a caller that wanted the overrides is told");
    assert_eq!(with_chain(true, |c| c.shd("cx_a")), text("a"));
    std::thread::spawn(|| with_chain_if_here(true, |c| c.shd("cx_a"))).join().unwrap();
    assert!(!take_told(), "one that takes the shipped text where it must is not");
}

#[test]
fn the_reader_is_registered_once() {
    let _g = alone();
    drop(fresh());
    assert!(!set_reader(read));
}

#[test]
fn an_engine_text_is_read_once_an_edge() {
    let _g = alone();
    let mut live = fresh();
    shim(0, &[("inc_target", b"\xEF\xBB\xBF// target")]);
    assert_eq!((live.engine("inc_target").as_deref(), live.engine("INC_TARGET").as_deref()), (Some("// target"), Some("// target")));
    assert_eq!((live.engine("absent_shd"), live.engine("absent_shd")), (None, None));
    let reads = |all: Vec<String>| all.iter().filter(|a| a.starts_with("engine ")).count();
    assert_eq!(reads(asked()), 2, "a repeat, whatever its case and an absent one too, is not read again");
    SHIM.lock().edge = 11;
    live.engine("inc_target");
    assert_eq!(reads(asked()), 1, "a new content edge drops them");
    edge();
    live.engine("inc_target");
    assert_eq!(reads(asked()), 1, "and so does a module edge or a reload");
}

#[test]
fn a_file_on_the_disk_that_cannot_be_read_is_not_asked_of_the_engine() {
    let _g = alone();
    let mut live = fresh();
    for says in [SAYS_ON_DISK, SAYS_NO_ENGINE] {
        shim(says, &[("inc_target", b"stale")]);
        assert_eq!(live.engine("inc_target"), None);
        assert_eq!(asked(), ["fresh inc_target"]);
    }
}

#[test]
fn the_shim_says_what_the_splice_may_ask_for() {
    let _g = alone();
    let mut live = fresh();
    for (says, bridge, host, stub) in
        [(0, false, false, false), (SAYS_BRIDGE, true, false, false), (SAYS_HOST, false, true, true)]
    {
        shim(says, &[]);
        set_stub(stub);
        assert_eq!(live.gates(), Gates { bridge, host, stub });
    }
    assert!(set_stub(false) && !stubbed());
    shim(SAYS_CONTENT | SAYS_UP, &[]);
    assert!(live.from_content("a") && live.up());
    shim(0, &[]);
    assert!(!live.from_content("a") && !live.up());
}

#[test]
fn the_clients_build_is_read_off_its_name() {
    let _g = alone();
    let mut live = fresh();
    shim(0, &[("", b"8193.37-17")]);
    assert_eq!(live.build(), BuildVersion { version: 8193, revision: 37 });
    shim(0, &[]);
    assert_eq!(live.build(), BuildVersion { version: 0, revision: 0 });
}
