//! Live `CNWCMessage*` and `CClientExoApp*` bridge (mirrors `managed/Framework/ClientApi.cs`).

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

static LIVE_MESSAGE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LIVE_EXO_APP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
pub fn live_message() -> *mut c_void {
    LIVE_MESSAGE.load(Ordering::Acquire)
}

#[inline]
pub fn set_live_message(ptr: *mut c_void) {
    LIVE_MESSAGE.store(ptr, Ordering::Release);
}

#[inline]
pub fn live_exo_app() -> *mut c_void {
    LIVE_EXO_APP.load(Ordering::Acquire)
}

#[inline]
pub fn set_live_exo_app(ptr: *mut c_void) {
    LIVE_EXO_APP.store(ptr, Ordering::Release);
}

/// Forward a raw player-to-server packet through the live `CNWCMessage*`.
///
/// # Safety
/// `payload` must be readable for `len` bytes if `len > 0` and match the engine's 3-byte reserved header when required.
pub unsafe fn send(major: u8, minor: u8, payload: *const u8, len: u32) -> bool {
    let msg = live_message();
    let Some(send_fn) = crate::engine::engine_gen::fns::send_player_to_server_message() else {
        return false;
    };
    if msg.is_null() {
        return false;
    }
    unsafe { send_fn(msg as usize as isize, major, minor, payload.cast_mut(), len) };
    true
}

/// Send an ASCII payload with the 3-byte leading reservation required by `SendPlayerToServerMessage`.
pub fn send_ascii(major: u8, minor: u8, payload: &[u8]) -> bool {
    let mut buf = Vec::with_capacity(3 + payload.len());
    buf.extend_from_slice(&[0u8; 3]);
    buf.extend_from_slice(payload);
    unsafe { send(major, minor, buf.as_ptr(), buf.len() as u32) }
}

/// Advertise one client device property pair `(name, value)` onto `msg` (`CNWCMessage*`).
pub fn advertise_device_property(msg: *mut c_void, name: &[u8], value: i32) -> bool {
    if msg.is_null() {
        return false;
    }
    let Some(send_fn) = crate::engine::engine_gen::fns::send_device_advertise_property() else {
        return false;
    };
    let exo = crate::platform::native::OwnedExoString::new(name);
    unsafe { send_fn(msg as usize as isize, exo.as_isize(), value) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_api_atomic_slots_roundtrip() {
        let mut sentinel_msg = 1u8;
        let mut sentinel_app = 2u8;
        let msg_ptr = (&raw mut sentinel_msg).cast::<c_void>();
        let app_ptr = (&raw mut sentinel_app).cast::<c_void>();
        set_live_message(msg_ptr);
        set_live_exo_app(app_ptr);
        assert_eq!(live_message(), msg_ptr);
        assert_eq!(live_exo_app(), app_ptr);
        set_live_message(core::ptr::null_mut());
        set_live_exo_app(core::ptr::null_mut());
        assert!(live_message().is_null());
        assert!(live_exo_app().is_null());
    }
}
