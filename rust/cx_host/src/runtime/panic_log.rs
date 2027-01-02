//! What a Rust panic leaves behind: one line at the end of cx.log. The library aborts on a panic, and an abort with no
//! line before it looks the same whatever caused it.
//!
//! The line is written from here and not through the managed logger: a panic can come from a call C# made without a GC
//! transition, and entering managed code from one ends the process before the line is out.

use alloc::format;
use alloc::string::String;
use core::fmt::Display;
use core::panic::Location;

use crate::platform::fs_os::append_file_private;
use crate::platform::image::sleep_ms;
use crate::platform::sync::SpinMutex;
use crate::runtime::log::sanitize_log_str;

/// Between two tries to write the line. The first wait also lets the writer start on lines queued just before the panic.
const TURN_MS: u32 = 50;
/// After this long the line goes in whatever the writer is doing: it may be waiting for the thread that panicked.
const MOST_MS: u32 = 2000;

/// The log's writer puts a batch where the file ended when it opened it, so a line added meanwhile would be overwritten.
/// The two take turns through `writing`.
struct PanicLogState {
    path: String,
    writing: bool,
}

static STATE: SpinMutex<PanicLogState> = SpinMutex::new(PanicLogState { path: String::new(), writing: false });

/// The writer is about to open the log; waits while a panic's line goes in.
pub fn writer_starts() {
    STATE.lock().writing = true;
}

/// The writer has closed the log, which goes on in the file `path` from here; the same file as before when it is empty.
pub fn writer_ends(path: &str) {
    let path = String::from(path);
    let mut log = STATE.lock();
    log.writing = false;
    if !path.is_empty() {
        log.path = path;
    }
}

/// Put the panic's line at the end of the log, or nothing when the log has no file yet.
pub fn report(message: &dyn Display, at: Option<&Location<'_>>) {
    let line = line(message, at);
    let mut waited = 0;
    loop {
        sleep_ms(TURN_MS);
        waited += TURN_MS;
        let last = waited >= MOST_MS;
        if put(&line, last) || last {
            return;
        }
    }
}

/// One try; false while the writer is at work, unless `now`. It takes the path along, so a second panic adds nothing.
fn put(line: &str, now: bool) -> bool {
    let Some(mut log) = STATE.try_lock() else {
        return false;
    };
    if log.writing && !now {
        return false;
    }
    let path = core::mem::take(&mut log.path);
    if !path.is_empty() {
        append_file_private(&path, line.as_bytes());
    }
    true
}

fn line(message: &dyn Display, at: Option<&Location<'_>>) -> String {
    let said = match at {
        Some(l) => format!("{message} (at {}:{}:{})", l.file(), l.line(), l.column()),
        None => format!("{message}"),
    };
    let said = sanitize_log_str(&said).unwrap_or(said);
    format!("[cx] Rust panic, the game ends here: {said}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(miri, ignore = "Miri runs no file system")]
    fn a_panic_leaves_one_line_at_the_end_of_the_log() {
        let path = std::env::temp_dir().join(format!("cx-panic-log-{}.log", std::process::id()));
        std::fs::write(&path, "before\n").unwrap();
        let read = || std::fs::read_to_string(&path).unwrap();

        report(&"no file yet", None);
        assert_eq!(read(), "before\n");

        writer_starts();
        writer_ends(path.to_str().unwrap());
        let at = Location::caller();
        report(&"two\nlines", Some(at));
        let want = format!(
            "before\n[cx] Rust panic, the game ends here: two\\nlines (at {}:{}:{})\n",
            at.file(),
            at.line(),
            at.column()
        );
        assert_eq!(read(), want);

        // A second panic.
        report(&"again", None);
        assert_eq!(read(), want);

        // The line waits for a batch to be written, which leaves the log in the same file, but not for ever.
        writer_ends(path.to_str().unwrap());
        writer_starts();
        assert!(!put("late\n", false));
        assert_eq!(read(), want);
        writer_ends("");
        assert!(put("late\n", false));
        assert_eq!(read(), format!("{want}late\n"));
        writer_ends(path.to_str().unwrap());
        writer_starts();
        assert!(put("now\n", true));
        assert_eq!(read(), format!("{want}late\nnow\n"));
        writer_ends("");
        std::fs::remove_file(&path).unwrap();
    }
}
