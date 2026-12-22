use std::string::ToString;
use std::vec;

use super::*;
use crate::TEST_SERIAL;

/// What the fake shim says and holds, and what it was asked, in order.
struct ShimState {
    says: u32,
    holds: Vec<(&'static str, &'static [u8])>,
    asked: Vec<String>,
}

static SHIM: SpinMutex<ShimState> = SpinMutex::new(ShimState { says: 0, holds: Vec::new(), asked: Vec::new() });

unsafe extern "C" fn read(kind: u32, name: *const u8, len: usize, _quiet: u8, reply: *mut Reply) -> u32 {
    let name = String::from_utf8(unsafe { core::slice::from_raw_parts(name, len) }.to_vec()).unwrap();
    // held by nobody during a read, or an edge raised from inside one would wait for ever
    drop(CHAIN.try_lock().expect("no lock is held across the callback"));
    let mut s = SHIM.lock();
    if kind != KIND_STATE {
        s.asked.push([if kind == KIND_LOOK { "look " } else { "" }, &name].concat());
        let held = s.holds.iter().find(|(r, _)| *r == name).map(|(_, b)| b.to_vec());
        unsafe { (*reply).0 = held };
    }
    s.says
}

fn shim(says: u32, holds: &[(&'static str, &'static [u8])]) {
    *SHIM.lock() = ShimState { says, holds: holds.to_vec(), asked: Vec::new() };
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
    assert!(!set_reader(read));
}
