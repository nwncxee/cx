//! Debug labels and object names through `VK_EXT_debug_utils`; every function
//! is a no-op when the extension is off.
//!
//! Names are copied into a stack buffer with a NUL appended (cut at the first NUL and, when longer than
//! [`NAME_CAP`] - 1 bytes, at the last character boundary that fits), so naming allocates nothing.

use ash::vk;
use core::ffi::CStr;

use crate::backend::Shared;
use crate::error::floor_char_boundary;

/// The longest name passed to the driver, NUL included.
pub const NAME_CAP: usize = 256;

/// Label state.
pub struct Labels {
    /// Open `vkCmdBeginDebugUtilsLabelEXT` scopes in the command buffer being recorded.
    pub(crate) depth: u32,
    /// A list that left a label open has been logged; once is enough to find it.
    pub(crate) leak_logged: bool,
}

impl Labels {
    /// None open.
    pub const fn new() -> Self {
        Self { depth: 0, leak_logged: false }
    }
}

/// `name` as a NUL-terminated string in `buf`: cut at its first NUL, then to fit.
pub(crate) fn cstr_in<'b>(buf: &'b mut [u8; NAME_CAP], name: &str) -> &'b CStr {
    let raw = name.as_bytes();
    let end = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
    // `end` is a NUL's index or the length, both char boundaries, so the floor below stays on one.
    let n = floor_char_boundary(name, end.min(NAME_CAP - 1));
    buf[..n].copy_from_slice(&raw[..n]);
    buf[n] = 0;
    // The NUL at `n` is the first: `raw[..n]` holds none (cut at the first).
    CStr::from_bytes_until_nul(&buf[..=n]).unwrap_or_default()
}

/// Names a Vulkan object (`vkSetDebugUtilsObjectNameEXT`); an empty name names nothing.
pub(crate) fn name_object<H: vk::Handle>(sh: &Shared, handle: H, name: &str) {
    let Some(du) = sh.gpu.ext.debug_utils.as_ref() else {
        return;
    };
    if name.is_empty() {
        return;
    }
    let mut buf = [0u8; NAME_CAP];
    let c = cstr_in(&mut buf, name);
    let info = vk::DebugUtilsObjectNameInfoEXT::default().object_handle(handle).object_name(c);
    // SAFETY: `info` and the name it points at live across the call; the handle belongs to this device. A
    // refused name changes nothing, so the result is dropped.
    let _ = unsafe { du.set_debug_utils_object_name(&info) };
}

/// Opens a label scope in `cmd`.
pub(crate) fn begin(sh: &Shared, labels: &mut Labels, cmd: vk::CommandBuffer, name: &str) {
    let Some(du) = sh.gpu.ext.debug_utils.as_ref() else {
        return;
    };
    let mut buf = [0u8; NAME_CAP];
    let c = cstr_in(&mut buf, name);
    let label = vk::DebugUtilsLabelEXT::default().label_name(c);
    // SAFETY: `cmd` is in the recording state (the caller records into it); `label` lives across the call.
    unsafe { du.cmd_begin_debug_utils_label(cmd, &label) };
    labels.depth += 1;
}

/// Closes the innermost scope (no-op at depth 0, so the depth never goes below zero).
pub(crate) fn end(sh: &Shared, labels: &mut Labels, cmd: vk::CommandBuffer) {
    if labels.depth == 0 {
        return;
    }
    let Some(du) = sh.gpu.ext.debug_utils.as_ref() else {
        return;
    };
    // SAFETY: `cmd` is recording and holds an open label (`depth > 0`).
    unsafe { du.cmd_end_debug_utils_label(cmd) };
    labels.depth -= 1;
}

/// Closes every scope still open (the recording is ending); returns how many were left open. The first list
/// that leaves more than its own label open is logged once by `list` name.
pub(crate) fn end_all(sh: &Shared, labels: &mut Labels, cmd: vk::CommandBuffer) -> u32 {
    let open = labels.depth;
    while labels.depth > 0 {
        end(sh, labels, cmd);
        if sh.gpu.ext.debug_utils.is_none() {
            labels.depth = 0;
        }
    }
    open
}

/// Logs once that list `list` left `open` labels open past its own (`execute` calls it after [`end_all`] when the
/// count is above one).
pub(crate) fn note_leak(labels: &mut Labels, list: &str, open: u32) {
    if labels.leak_logged || open <= 1 {
        return;
    }
    labels.leak_logged = true;
    let mut l = crate::error::LineBuf::new();
    let _ = core::fmt::Write::write_fmt(
        &mut l,
        format_args!("VkBackend: list {list} left {} label(s) open -- the submit closed them (logged once)", open - 1),
    );
    cx_host::runtime::log::global_always(l.as_str());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cut_at_nul_and_capacity() {
        let mut buf = [0u8; NAME_CAP];
        assert_eq!(cstr_in(&mut buf, "shadow pass").to_bytes(), b"shadow pass");
        assert_eq!(cstr_in(&mut buf, "a\0b").to_bytes(), b"a");
        assert_eq!(cstr_in(&mut buf, "").to_bytes(), b"");
        let long = "é".repeat(200);
        let c = cstr_in(&mut buf, &long);
        assert!(c.to_bytes().len() <= NAME_CAP - 1);
        assert!(core::str::from_utf8(c.to_bytes()).is_ok());
    }

    #[test]
    fn leak_logged_once() {
        let mut l = Labels::new();
        note_leak(&mut l, "x", 1);
        assert!(!l.leak_logged);
        note_leak(&mut l, "x", 3);
        assert!(l.leak_logged);
    }
}
