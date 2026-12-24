//! Depth of field's C ABI (`cx_alloy::dof`), for the shim's `DepthOfField`: the record, the focus read and its
//! landing, and the focus rules the approved examples and goldens call. The shim keeps the setting, the session's
//! refusal and the device's readiness check.
//!
//! **Thread:** every export is the game thread's (a read lands through the shim's `WhenDone`, on that thread).

use cx_alloy::dof::{self, DOF, DofFrame, DofOut};
use cx_core::alloy::pass::dof::{Band, Scene};
use cx_vk::Device;
use cx_vk::types::{DofCmd, ImageId};

use super::pass::{dev_in, out_ok};

/// # Safety
/// `p` null, or valid and aligned for a read.
unsafe fn frame_in<'a, T>(p: *const T) -> Option<&'a T> {
    if p.is_null() || !p.is_aligned() { None } else { Some(unsafe { &*p }) }
}

/// The effect on frame `f`: RECORDED with the dispatch in `out.cmd` and its bytes pending; IDLE; NEED_ROOM; FAILED
/// with `out.why` (`cx_alloy::dof::why`). Also returned.
///
/// # Safety
/// `dev` as [`dev_in`]; `f` readable and aligned; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_dof_record(dev: *const Device, f: *const DofFrame, out: *mut DofOut) -> u8 {
    let (Some(d), Some(f)) = (unsafe { dev_in(dev) }, unsafe { frame_in(f) }) else { return cx_alloy::status::FAILED };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let mut o = DofOut::default();
    let photo = dof::photo_focus();
    let amount = photo.map_or_else(dof::amount, |(_, blur)| blur);
    DOF.lock().record(d, f, &dof::knobs(), amount, photo.map(|(band, _)| band), &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The focus read on frame `f`, for the Mouse and Dynamic focus: RECORDED with the copies pending, `out.ticket` for
/// `WhenDone` and `out.read` the buffer they land in; IDLE; NEED_ROOM; FAILED with `out.why`. Also returned.
///
/// # Safety
/// As [`cxrs_alloy_dof_record`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_dof_ask(dev: *const Device, f: *const DofFrame, out: *mut DofOut) -> u8 {
    let (Some(d), Some(f)) = (unsafe { dev_in(dev) }, unsafe { frame_in(f) }) else { return cx_alloy::status::FAILED };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let mut o = DofOut::default();
    DOF.lock().ask(d, f, dof::knobs().focus, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Read `ticket` landed: `ran` 1 with the buffer's three floats at `got`, or 0 (refused, or not read). 1 when the pass
/// took it, 0 for a read it no longer waits on.
///
/// # Safety
/// `got` null (taken as not read), or readable and aligned for three floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_dof_landed(ticket: i32, ran: u8, got: *const [f32; 3]) -> u8 {
    let read = unsafe { frame_in(got) }.copied();
    DOF.lock().landed(ticket, ran != 0 && read.is_some(), read.unwrap_or_default()) as u8
}

/// The metres under the mouse, as last read.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_dof_mouse_depth() -> f32 {
    DOF.lock().mouse_depth()
}

/// World edge, or a camera cut: the next frame takes its focus whole.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_dof_revoke() {
    DOF.lock().revoke();
}

/// Context loss: the focus and its reads start over; the device's objects stay with it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_dof_reset() {
    DOF.lock().reset();
}

/// Destroys what the pass made on `dev`, and forgets it.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_dof_drop(dev: *const Device) {
    match unsafe { dev_in(dev) } {
        Some(d) => DOF.lock().drop_on(d),
        None => DOF.lock().reset(),
    }
}

/// The focus the stock rules give scene `s` under the `dof` settings now, into `band`. 0 for a bad pointer.
///
/// # Safety
/// `s` readable and aligned; `band` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_dof_focus(s: *const Scene, band: *mut Band) -> u8 {
    let Some(s) = (unsafe { frame_in(s) }) else { return 0 };
    if !out_ok(band) {
        return 0;
    }
    unsafe { band.write(cx_core::alloy::pass::dof::focus(s, &dof::knobs())) };
    1
}

/// The focus a step of `dt` seconds from `cur` nearer `target`, into `band`. 0 for a bad pointer.
///
/// # Safety
/// `cur` and `target` readable and aligned; `band` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_dof_ease(cur: *const Band, target: *const Band, dt: f32, band: *mut Band) -> u8 {
    let (Some(c), Some(t)) = (unsafe { frame_in(cur) }, unsafe { frame_in(target) }) else { return 0 };
    if !out_ok(band) {
        return 0;
    }
    unsafe { band.write(cx_core::alloy::pass::dof::ease(c, t, dt)) };
    1
}

/// One dispatch in AMD's terms from Alloy's under `dof.amount` now, into `cmd`. 0 for a bad pointer.
///
/// # Safety
/// `band` readable and aligned; `cmd` writable and aligned.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_alloy_dof_command(
    color: u32,
    depth: u32,
    output: u32,
    band: *const Band,
    height: i32,
    near: f32,
    far: f32,
    jitter_u: f32,
    jitter_v: f32,
    cmd: *mut DofCmd,
) -> u8 {
    let Some(b) = (unsafe { frame_in(band) }) else { return 0 };
    if !out_ok(cmd) {
        return 0;
    }
    let (c, d, o) = (ImageId(color), ImageId(depth), ImageId(output));
    unsafe { cmd.write(dof::command(c, d, o, b, height, near, far, [jitter_u, jitter_v], dof::amount())) };
    1
}

/// The byte sizes of `DofFrame`, `DofOut` and `Scene` (`which` 0, 1, 2), for the shim's mirror check; 0 past them.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_dof_abi_size(which: u32) -> usize {
    match which {
        0 => size_of::<DofFrame>(),
        1 => size_of::<DofOut>(),
        2 => size_of::<Scene>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let failed = cx_alloy::status::FAILED;
        let (f, mut o) = (DofFrame::default(), DofOut::default());
        assert_eq!(unsafe { cxrs_alloy_dof_record(core::ptr::null(), &f, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_dof_ask(core::ptr::null(), &f, &mut o) }, failed);
        let (s, mut b) = (Scene::default(), Band::default());
        assert_eq!(unsafe { cxrs_alloy_dof_focus(core::ptr::null(), &mut b) }, 0);
        assert_eq!(unsafe { cxrs_alloy_dof_focus(&s, core::ptr::null_mut()) }, 0);
        // the band read from and the one written are distinct: one borrowed both ways at once is undefined behaviour
        let mut eased = Band::default();
        assert_eq!(unsafe { cxrs_alloy_dof_ease(&b, core::ptr::null(), 0.1, &mut eased) }, 0);
        let no = core::ptr::null_mut();
        assert_eq!(unsafe { cxrs_alloy_dof_command(1, 2, 3, core::ptr::null(), 8, 0.1, 100.0, 0.0, 0.0, no) }, 0);
        assert_eq!(unsafe { cxrs_alloy_dof_landed(-5, 1, core::ptr::null()) }, 0);
        let sizes = [0, 1, 2, 3].map(|w| cxrs_alloy_dof_abi_size(w));
        assert_eq!(sizes, [92, 64, 28, 0]);
    }
}
