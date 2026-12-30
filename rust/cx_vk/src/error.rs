//! Refusals, the device's rate-limited fault log, and the bounded text writer every string-out export uses.
//!
//! [`FaultLog`] counts in a saturating `u64`: a count that wrapped would fall back under the logging limit and
//! log every refusal again.

use alloc::string::String;
use core::fmt::{self, Write};

/// Why a call did nothing. The C ABI hands out [`Refusal::code`]; 0 is never a refusal.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
#[repr(u8)]
pub enum Refusal {
    /// A game-thread entry point was called from another thread.
    OffThread = 1,
    /// A game-thread entry point was entered while another was still running on that thread.
    Reentered = 2,
    /// Teardown has begun: worker calls refuse.
    Closing = 3,
    /// The device was lost; later recording refuses and pending completions drain as never ran.
    DeviceLost = 4,
    /// An id named nothing live (wrong generation, destroyed, or never made).
    Stale = 5,
    /// An argument was out of range or misaligned, or the command stream was malformed.
    BadArg = 6,
    /// The device lacks the feature (mesh shaders, depth clamp, FSR, a format, an extension).
    Unsupported = 7,
    /// No heap had room; the shim may evict and call again with `after_evict` set.
    NoRoom = 8,
    /// A Vulkan or library call failed with a result none of the above names.
    Driver = 9,
    /// Not ready yet (an async pipeline in flight, a size settling, a prewarm running); ask again later.
    NotYet = 10,
    /// A pipeline refused for what may pass, between two tries: nothing is being built, and asking again is what has it
    /// tried again.
    Later = 11,
}

impl Refusal {
    /// Could the same call be answered differently a moment later, with nothing about it changed? Room comes back
    /// as submits finish, a build in flight lands, and a driver call that failed for want of memory may not fail
    /// again. A bad argument, a dead id or a lost device answer the same every time.
    #[inline]
    pub const fn transient(self) -> bool {
        matches!(self, Refusal::NoRoom | Refusal::NotYet | Refusal::Driver | Refusal::Later)
    }

    /// Is the caller to do without for now and to ask again? Only one that waits for builds tells the two apart: under
    /// [`Refusal::NotYet`] one is on its way.
    #[inline]
    pub const fn ask_again(self) -> bool {
        matches!(self, Refusal::NotYet | Refusal::Later)
    }

    /// The byte the C ABI reports this refusal as.
    #[inline]
    pub const fn code(self) -> u8 {
        self as u8
    }
}

/// A call's answer: the value, or why there is none.
pub type Outcome<T> = Result<T, Refusal>;

/// Refusals that are logged before the rest are only counted.
pub const LOGGED_FAULTS: u64 = 16;

/// Bytes of the last fault's text kept for `cxrs_vk_dev_last_fault`; longer text is cut at a char boundary.
pub const FAULT_TEXT_CAP: usize = 480;

/// How much of the last refusal was told.
#[derive(Clone, Copy)]
enum Told {
    /// A line in the log, or no refusal yet.
    Logged,
    /// Its text is kept and the log has no line of it.
    TextOnly,
    /// Its kind alone.
    Nothing,
}

/// The device's refusal record: a count, the last refusal's kind and text, and whether it was for want of room.
/// Owned by [`crate::backend::Backend::faults`]; game thread only.
pub struct FaultLog {
    count: u64,
    /// Lines logged, at most [`LOGGED_FAULTS`]: a refusal only counted takes none of them.
    said: u64,
    /// What the log and [`FaultLog::last_text`] hold of the last refusal.
    last_told: Told,
    last: String,
    last_kind: Option<Refusal>,
    last_no_room: bool,
}

impl FaultLog {
    /// An empty log; [`FaultLog::reserve`] gives it its text buffer once, at device open.
    pub const fn new() -> Self {
        Self { count: 0, said: 0, last_told: Told::Logged, last: String::new(), last_kind: None, last_no_room: false }
    }

    /// Allocates the last-fault buffer so a later [`FaultLog::note`] allocates nothing.
    pub fn reserve(&mut self) {
        self.last.reserve(FAULT_TEXT_CAP);
    }

    /// True while a refusal is still logged: a hot path builds its message only then and otherwise calls
    /// [`FaultLog::count_only`].
    #[inline]
    pub fn logging(&self) -> bool {
        self.said < LOGGED_FAULTS
    }

    /// Records a refusal: counts it, keeps its text as the last fault, logs it while [`FaultLog::logging`]
    /// (the 16th line says further ones are only counted), and returns `kind` so a caller can `return Err(..)`.
    pub fn note(&mut self, kind: Refusal, why: fmt::Arguments<'_>) -> Refusal {
        self.count = self.count.saturating_add(1);
        self.last_kind = Some(kind);
        self.last_no_room = kind == Refusal::NoRoom;
        self.last.clear();
        let _ = Bounded { s: &mut self.last, cap: FAULT_TEXT_CAP }.write_fmt(why);
        self.last_told = if self.logging() { Told::Logged } else { Told::TextOnly };
        if self.logging() {
            self.said += 1;
            let mut line = LineBuf::new();
            let _ = write!(line, "VkBackend: REFUSED {}", self.last);
            if self.said == LOGGED_FAULTS {
                let _ = line.write_str(" -- further refusals are only counted");
            }
            cx_host::runtime::log::global_always(line.as_str());
        }
        kind
    }

    /// Counts a refusal with no text (a hot path past the logged ones, or one its owner names).
    #[inline]
    pub fn count_only(&mut self, kind: Refusal) -> Refusal {
        self.count = self.count.saturating_add(1);
        self.last_told = Told::Nothing;
        self.last_kind = Some(kind);
        self.last_no_room = kind == Refusal::NoRoom;
        kind
    }

    /// Records `kind` as the last refusal without counting it ([`crate::backend::Device::game`] does this for
    /// every refusal; the slice that refused counts it with [`FaultLog::note`] or [`FaultLog::count_only`]).
    #[inline]
    pub fn set_last(&mut self, kind: Refusal) {
        self.last_kind = Some(kind);
        self.last_no_room = kind == Refusal::NoRoom;
    }

    /// The last refusal's reason when the log does not hold it: its text, or that it gave none. `None` when logged.
    pub fn last_unlogged(&self) -> Option<&str> {
        match self.last_told {
            Told::Logged => None,
            Told::TextOnly => Some(&self.last),
            Told::Nothing => Some("a refusal that was only counted"),
        }
    }

    /// Refusals since open.
    pub fn count(&self) -> u64 {
        self.count
    }

    /// The last refusal's text ("" when none had text).
    pub fn last_text(&self) -> &str {
        &self.last
    }

    /// The last refusal's kind.
    pub fn last_kind(&self) -> Option<Refusal> {
        self.last_kind
    }

    /// Was the last refusal for want of heap room?
    pub fn last_was_room(&self) -> bool {
        self.last_no_room
    }
}

impl Default for FaultLog {
    fn default() -> Self {
        Self::new()
    }
}

/// Appends to a `String` up to `cap` bytes, cutting at a char boundary; never allocates past `cap`.
struct Bounded<'a> {
    s: &'a mut String,
    cap: usize,
}

impl Write for Bounded<'_> {
    fn write_str(&mut self, t: &str) -> fmt::Result {
        let room = self.cap.saturating_sub(self.s.len());
        self.s.push_str(&t[..floor_char_boundary(t, room)]);
        Ok(())
    }
}

/// The largest index `<= at` that is a char boundary of `s` (`s.len()` when `at` is past it).
pub fn floor_char_boundary(s: &str, at: usize) -> usize {
    if at >= s.len() {
        return s.len();
    }
    let mut i = at;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Bytes of one log line built on the stack.
pub const LINE_CAP: usize = 640;

/// One log line built on the stack, cut at [`LINE_CAP`] bytes at a char boundary.
pub struct LineBuf {
    buf: [u8; LINE_CAP],
    len: usize,
}

impl LineBuf {
    /// An empty line.
    pub const fn new() -> Self {
        Self { buf: [0; LINE_CAP], len: 0 }
    }

    /// The line so far. Always valid UTF-8: only whole chars are appended.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl Default for LineBuf {
    fn default() -> Self {
        Self::new()
    }
}

impl Write for LineBuf {
    fn write_str(&mut self, t: &str) -> fmt::Result {
        let take = floor_char_boundary(t, LINE_CAP - self.len);
        self.buf[self.len..self.len + take].copy_from_slice(&t.as_bytes()[..take]);
        self.len += take;
        Ok(())
    }
}

/// Text written into a caller's buffer: copies what fits (cut at a char boundary) and counts the whole length,
/// so a string-out export returns the full length and the caller retries with a larger buffer when it was cut.
/// A cut text fills the buffer: the bytes a whole char did not fit into (at most three) are spaces, so a caller
/// that reads the buffer to its capacity instead of asking again still reads valid UTF-8.
pub struct TextOut<'a> {
    out: &'a mut [u8],
    written: usize,
    total: usize,
    /// The text did not fit: nothing later is appended, so what was copied stays a prefix of the text.
    cut: bool,
}

impl<'a> TextOut<'a> {
    /// Writes into `out` (which may be empty: then only the length is counted).
    pub fn new(out: &'a mut [u8]) -> Self {
        Self { out, written: 0, total: 0, cut: false }
    }

    /// The whole text's length in bytes, written or not.
    pub fn total(&self) -> usize {
        self.total
    }

    /// Bytes of the text copied into the buffer: whole chars only, without a cut text's padding.
    pub fn written(&self) -> usize {
        self.written
    }

    /// Writes `s` and returns the whole length: the usual one-string export body.
    pub fn put(out: &'a mut [u8], s: &str) -> usize {
        let mut t = Self::new(out);
        let _ = t.write_str(s);
        t.total
    }
}

impl Write for TextOut<'_> {
    fn write_str(&mut self, t: &str) -> fmt::Result {
        self.total = self.total.saturating_add(t.len());
        if self.cut {
            return Ok(());
        }
        let room = self.out.len() - self.written;
        let take = floor_char_boundary(t, room);
        self.out[self.written..self.written + take].copy_from_slice(&t.as_bytes()[..take]);
        self.written += take;
        if take < t.len() {
            self.cut = true;
            self.out[self.written..].fill(b' ');
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_refusal_that_can_pass_is_transient() {
        for k in [Refusal::NoRoom, Refusal::NotYet, Refusal::Driver, Refusal::Later] {
            assert!(k.transient(), "{k:?}");
        }
        for k in [
            Refusal::OffThread,
            Refusal::Reentered,
            Refusal::Closing,
            Refusal::DeviceLost,
            Refusal::Stale,
            Refusal::BadArg,
            Refusal::Unsupported,
        ] {
            assert!(!k.transient(), "{k:?}");
        }
    }

    #[test]
    fn a_pipeline_on_its_way_or_between_two_tries_is_asked_for_again() {
        for k in [Refusal::NotYet, Refusal::Later] {
            assert!(k.ask_again(), "{k:?}");
        }
        for k in [Refusal::NoRoom, Refusal::Driver, Refusal::Unsupported, Refusal::BadArg, Refusal::DeviceLost] {
            assert!(!k.ask_again(), "{k:?}");
        }
    }

    #[test]
    fn text_out_counts_the_whole_and_cuts_at_a_char() {
        let mut buf = [0u8; 4];
        let n = TextOut::put(&mut buf, "ab\u{e9}cd");
        assert_eq!(n, 6);
        assert_eq!(&buf[..4], "ab\u{e9}".as_bytes());
    }

    #[test]
    fn a_cut_text_stays_a_prefix_and_pads_with_spaces() {
        let mut buf = [0xFFu8; 4];
        let mut t = TextOut::new(&mut buf);
        let _ = t.write_str("abc");
        let _ = t.write_str("\u{e9}");
        let _ = t.write_str("z");
        assert_eq!((t.total(), t.written()), (6, 3), "the two-byte char did not fit and the later byte is not appended");
        assert_eq!(&buf, b"abc ");
        assert!(core::str::from_utf8(&buf).is_ok());
    }

    #[test]
    fn a_text_that_fits_is_exact_and_an_empty_buffer_only_counts() {
        let mut buf = [0u8; 8];
        let mut t = TextOut::new(&mut buf);
        let _ = t.write_str("ab");
        let _ = t.write_str("cd");
        assert_eq!((t.total(), t.written()), (4, 4));
        assert_eq!(&buf[..4], b"abcd");
        assert_eq!(buf[4..], [0u8; 4], "nothing past the text is touched when it fits");
        assert_eq!(TextOut::put(&mut [], "abc"), 3);
    }

    #[test]
    fn a_refusal_past_the_logged_ones_still_gives_its_reason() {
        let mut f = FaultLog::new();
        for k in 0..16 {
            f.note(Refusal::BadArg, format_args!("fault {k}"));
            assert_eq!(f.last_unlogged(), None, "line {k} is logged");
        }
        f.note(Refusal::BadArg, format_args!("the one that counts"));
        assert_eq!(f.last_unlogged(), Some("the one that counts"));
        f.count_only(Refusal::Stale);
        assert_eq!(f.last_unlogged(), Some("a refusal that was only counted"), "not the text of an older one");
    }

    #[test]
    fn a_refusal_only_counted_leaves_the_lines_to_the_others() {
        let mut f = FaultLog::new();
        for _ in 0..100 {
            f.count_only(Refusal::NoRoom);
        }
        assert!(f.logging());
        f.note(Refusal::BadArg, format_args!("seen"));
        assert_eq!((f.last_unlogged(), f.count()), (None, 101));
    }

    #[test]
    fn fault_count_saturates() {
        let mut f = FaultLog::new();
        f.count = u64::MAX;
        f.count_only(Refusal::Stale);
        assert_eq!(f.count(), u64::MAX);
    }
}
