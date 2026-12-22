use std::string::ToString;
use std::vec;

use super::*;
use crate::TEST_SERIAL;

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

/// Says what region it was handed, or refuses a stage named `cx_refused`.
unsafe extern "C" fn region(r: *const RegionIn, reply: *mut Reply) {
    drop(CHAIN.try_lock().expect("no lock is held across the callback"));
    let r = unsafe { &*r };
    let t = |l: Lent| core::str::from_utf8(unsafe { core::slice::from_raw_parts(l.ptr, l.len) }).unwrap();
    if t(r.fs) != "cx_refused" {
        let flags = [r.sky, r.fragment, r.quiet].map(|b| char::from(b'0' + b));
        let said = [t(r.vs), t(r.fs), t(r.what), t(r.ahead), t(r.seen), &String::from_iter(flags)].join("|");
        unsafe { (*reply).0 = Some(said.into_bytes()) };
    }
}

fn shim(says: u32, holds: &[(&'static str, &'static [u8])]) {
    *SHIM.lock() = ShimState { says, edge: 0, holds: holds.to_vec(), asked: Vec::new() };
}

fn asked() -> Vec<String> {
    core::mem::take(&mut SHIM.lock().asked)
}

/// A chain on this thread with nothing kept.
fn fresh() -> Live {
    set_reader(read, region);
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
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut live = fresh();
    shim(SAYS_KEEP | SAYS_RETRY, &[("cx_b", b"b")]);
    assert_eq!((live.shd("cx_a"), live.shd("cx_b")), (Lookup::TryAgain, text("b")));
    shim(SAYS_KEEP, &[("cx_a", b"back")]);
    assert_eq!((live.shd("cx_a"), live.shd("cx_b")), (text("back"), Lookup::Absent));
}

#[test]
fn a_module_is_not_text_and_the_look_has_its_own_reader() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    drop(fresh());
    shim(SAYS_KEEP, &[("cx_a", b"a")]);
    let elsewhere = || std::thread::spawn(|| with_chain(true, |c| c.shd("cx_a"))).join().unwrap();
    assert_eq!(elsewhere(), text("a"), "nobody has claimed it yet");
    claim_game_thread();
    asked();
    assert_eq!(elsewhere(), Lookup::Absent);
    assert_eq!(asked(), vec![String::new(); 0], "and the shim was not asked");
    assert_eq!(with_chain(true, |c| c.shd("cx_a")), text("a"));
}

#[test]
fn the_reader_is_registered_once() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    drop(fresh());
    assert!(!set_reader(read, region));
}

#[test]
fn an_engine_text_is_read_once_an_edge() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut live = fresh();
    for says in [SAYS_ON_DISK, SAYS_NO_ENGINE] {
        shim(says, &[("inc_target", b"stale")]);
        assert_eq!(live.engine("inc_target"), None);
        assert_eq!(asked(), ["fresh inc_target"]);
    }
}

#[test]
fn the_shim_says_what_the_splice_may_ask_for() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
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
fn a_region_is_handed_over_whole() {
    let _g = TEST_SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut live = fresh();
    assert!(live.hush(false), "opened quiet");
    let seen = ["a".to_string(), "b".to_string()];
    let mut r = Region { sky: true, fragment: false, vs: "v", fs: "f", what: "w", seen: &seen, ahead: "text" };
    assert_eq!(live.region(&r).as_deref(), Some("v|f|w|text|a\nb\n|100"));
    r.fs = "cx_refused";
    assert_eq!(live.region(&r), None);
}
