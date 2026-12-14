//! Host logging bridge and verified log-rotation byte helpers.

use alloc::string::String;
use core::sync::atomic::{AtomicUsize, Ordering};

/// Escape CR, LF, and C0/DEL/C1 control characters before crossing the FFI log bridge so untrusted
/// server strings cannot forge lines or emit terminal escapes in `cx.log`.
pub fn sanitize_log_str(msg: &str) -> Option<String> {
    let needs = msg
        .chars()
        .any(|c| c < ' ' || c == '\u{007F}' || ('\u{0080}'..='\u{009F}').contains(&c));
    if !needs {
        return None;
    }
    let mut out = String::with_capacity(msg.len() + 8);
    for c in msg.chars() {
        match c {
            '\r' => out.push_str("\\r"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' || c == '\u{007F}' || ('\u{0080}'..='\u{009F}').contains(&c) => {
                let b = c as u32;
                let hex = b"0123456789abcdef";
                out.push_str("\\x");
                out.push(hex[((b >> 4) & 0xF) as usize] as char);
                out.push(hex[(b & 0xF) as usize] as char);
            }
            _ => out.push(c),
        }
    }
    Some(out)
}

/// C ABI callback matching `RustHost`'s managed `[UnmanagedCallersOnly]` log bridge.
pub type FfiLogCb = unsafe extern "C" fn(ctx: usize, always: u8, msg: *const u8, len: usize);

/// Sink abstraction allowing tests, headless callers, and FFI bridges to share one log surface.
pub trait LogSink {
    fn info(&self, msg: &str);
    fn always(&self, msg: &str);
}

/// No-op log sink for pre-attach or headless callers.
pub struct NullLogSink;

impl LogSink for NullLogSink {
    fn info(&self, _msg: &str) {}
    fn always(&self, _msg: &str) {}
}

/// Log sink forwarding directly into a registered `FfiLogCb`.
pub struct FfiLogSink {
    pub cb: FfiLogCb,
    pub ctx: usize,
}

impl LogSink for FfiLogSink {
    fn info(&self, msg: &str) {
        if let Some(clean) = sanitize_log_str(msg) {
            unsafe { (self.cb)(self.ctx, 0, clean.as_ptr(), clean.len()) };
        } else {
            unsafe { (self.cb)(self.ctx, 0, msg.as_ptr(), msg.len()) };
        }
    }

    fn always(&self, msg: &str) {
        if let Some(clean) = sanitize_log_str(msg) {
            unsafe { (self.cb)(self.ctx, 1, clean.as_ptr(), clean.len()) };
        } else {
            unsafe { (self.cb)(self.ctx, 1, msg.as_ptr(), msg.len()) };
        }
    }
}

static GLOBAL_CB: AtomicUsize = AtomicUsize::new(0);
static GLOBAL_CTX: AtomicUsize = AtomicUsize::new(0);

/// Install (or clear with `None`) the global FFI log bridge used by late-bound subsystems.
pub fn set_global_log(cb: Option<FfiLogCb>, ctx: usize) {
    GLOBAL_CB.store(0, Ordering::Release);
    GLOBAL_CTX.store(ctx, Ordering::Release);
    if let Some(f) = cb {
        GLOBAL_CB.store(f as *const () as usize, Ordering::Release);
    }
}

fn emit_global(always: bool, msg: &str) {
    let fp = GLOBAL_CB.load(Ordering::Acquire);
    if fp == 0 {
        return;
    }
    let ctx = GLOBAL_CTX.load(Ordering::Acquire);
    let p = core::ptr::with_exposed_provenance::<()>(fp);
    let cb: FfiLogCb = unsafe { core::mem::transmute::<*const (), FfiLogCb>(p) };
    if let Some(clean) = sanitize_log_str(msg) {
        unsafe { cb(ctx, u8::from(always), clean.as_ptr(), clean.len()) };
    } else {
        unsafe { cb(ctx, u8::from(always), msg.as_ptr(), msg.len()) };
    }
}

pub fn global_info(msg: &str) {
    emit_global(false, msg);
}

pub fn global_always(msg: &str) {
    emit_global(true, msg);
}

#[inline]
pub fn utf8_trunc_len(bytes: &[u8], cap: usize) -> usize {
    cx_core::framework::config_text::utf8_trunc_len(bytes, cap)
}

#[inline]
pub fn keep_tail_start(tail: &[u8]) -> usize {
    cx_core::framework::config_text::log_keep_tail_start(tail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_log_escapes_controls_and_preserves_plain_text() {
        assert!(sanitize_log_str("plain ascii + UTF-8: café").is_none());
        assert_eq!(
            sanitize_log_str("a\nb\r\tc\x1b[31m\u{0085}").as_deref(),
            Some("a\\nb\\r\\tc\\x1b[31m\\x85")
        );
    }
}
