//! Pure-Rust inbound protocol ingress (`managed/Services/Hotkeys/HotkeyServerLinkService.cs`).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::services::hotkey_store::{parse_arm_set_payload, plan_arm_set};

use crate::engine::engine_gen::fns::HandleServerToPlayerMessageFn;
use crate::runtime::service::{HostContext, RustService};

const MAX_ARMED: usize = 256;
/// Inbound `ARM_SET_MINOR` packet byte cap (16 KiB): holds well over `MAX_ARMED` integer keycodes.
const MAX_ARM_SET_PACKET_BYTES: usize = 16 * 1024;
/// Generous inbound `POLICY_MINOR` packet byte cap (2 MiB): accommodates large card/policy batches while preventing OOM.
const MAX_POLICY_PACKET_BYTES: usize = 2 * 1024 * 1024;
/// Inbound `PRESENT_TOKEN_MINOR` payload byte cap: a token is `hotkey_store::TOKEN_LEN` (32) hex digits, so 64
/// leaves room for surrounding whitespace and nothing a real server sends is longer.
const MAX_PRESENT_TOKEN_BYTES: usize = 64;
const FRAME_MARKER: u8 = b'P';
const PORTAL_MAJOR: u8 = 0x2a;
const PORTAL_ACTIVATE: u8 = 1;
const DEVICE_MAJOR: u8 = 0x36;
const ARM_SET_MINOR: u8 = 0x42;
const PRESENT_TOKEN_MINOR: u8 = 0x44;
const POLICY_MINOR: u8 = 0x47;

pub type PresentTokenCb = unsafe extern "C" fn(tok_ptr: *const u8, tok_len: usize);
pub type ArmSetCb = unsafe extern "C" fn(additions_ptr: *const i32, additions_len: usize);
pub type PolicyApplyCb = unsafe extern "C" fn(payload_ptr: *const u8, payload_len: usize);

static ORIG_INBOUND: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static PRESENT_TOKEN_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ARM_SET_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static POLICY_APPLY_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
/// Set once an oversized token payload has been logged, so a server repeating it cannot flood `cx.log`.
static PRESENT_TOKEN_REFUSAL_LOGGED: AtomicBool = AtomicBool::new(false);

#[inline]
fn store_opt_fn<T: Copy>(slot: &AtomicPtr<c_void>, cb: Option<T>) {
    let p = match cb {
        Some(f) if core::mem::size_of::<T>() == core::mem::size_of::<*const c_void>() => {
            unsafe { core::mem::transmute_copy::<T, *const c_void>(&f) }.cast_mut()
        }
        _ => core::ptr::null_mut(),
    };
    slot.store(p, Ordering::Release);
}

pub fn set_callbacks(
    present_token: Option<PresentTokenCb>,
    arm_set: Option<ArmSetCb>,
    policy_apply: Option<PolicyApplyCb>,
) {
    store_opt_fn(&PRESENT_TOKEN_CB, present_token);
    store_opt_fn(&ARM_SET_CB, arm_set);
    store_opt_fn(&POLICY_APPLY_CB, policy_apply);
}

#[inline]
fn trim_ascii(bytes: &[u8]) -> &[u8] {
    let mut lo = 0;
    let mut hi = bytes.len();
    while lo < hi && bytes[lo].is_ascii_whitespace() {
        lo += 1;
    }
    while hi > lo && bytes[hi - 1].is_ascii_whitespace() {
        hi -= 1;
    }
    &bytes[lo..hi]
}

fn handle_present_token(payload: &[u8]) {
    let tok = trim_ascii(payload);
    if let Some(cb) = unsafe { crate::services::read_trampoline::<PresentTokenCb>(&PRESENT_TOKEN_CB) } {
        unsafe { cb(tok.as_ptr(), tok.len()) };
        return;
    }
    if tok.is_empty() {
        crate::runtime::hotkey_store::begin_session();
    } else {
        let _ = crate::runtime::hotkey_store::activate(tok);
    }
}

fn handle_arm_set(payload: &[u8]) {
    let trimmed = trim_ascii(payload);
    let proposed = parse_arm_set_payload(trimmed);
    let consented = crate::runtime::hotkey_store::consented_snapshot();
    let plan = plan_arm_set(&consented, &proposed, MAX_ARMED);
    if plan.rejected {
        crate::runtime::log::global_info(&format!(
            "ServerLink: refusing oversized arm set ({} > {MAX_ARMED})",
            proposed.len()
        ));
        return;
    }
    crate::runtime::hotkey_store::capture(&plan.capture);
    if let Some(cb) = unsafe { crate::services::read_trampoline::<ArmSetCb>(&ARM_SET_CB) } {
        unsafe { cb(plan.additions.as_ptr(), plan.additions.len()) };
    }
}

unsafe extern "C" fn on_inbound(self_ptr: isize, data: *mut u8, size: u32) -> u32 {
    crate::engine::client_api::set_live_message(core::ptr::with_exposed_provenance_mut(self_ptr as usize));
    let len = size as usize;
    if len >= 3 && !data.is_null() {
        let bytes = unsafe { core::slice::from_raw_parts(data, len) };
        if bytes[0] == FRAME_MARKER {
            if bytes[1] == PORTAL_MAJOR && bytes[2] == PORTAL_ACTIVATE {
                crate::runtime::log::global_always(
                    "server: portal activated -- the server sends this client on to another server",
                );
            } else if bytes[1] == DEVICE_MAJOR {
                let payload = &bytes[3..];
                match bytes[2] {
                    PRESENT_TOKEN_MINOR => {
                        if payload.len() > MAX_PRESENT_TOKEN_BYTES {
                            if !PRESENT_TOKEN_REFUSAL_LOGGED.swap(true, Ordering::Relaxed) {
                                crate::runtime::log::global_always(&format!(
                                    "ServerLink: refusing oversized present-token packet ({} > {MAX_PRESENT_TOKEN_BYTES} bytes); further ones are dropped silently",
                                    payload.len()
                                ));
                            }
                            return 1;
                        }
                        handle_present_token(payload);
                        return 1;
                    }
                    ARM_SET_MINOR => {
                        if payload.len() > MAX_ARM_SET_PACKET_BYTES {
                            crate::runtime::log::global_always(&format!(
                                "ServerLink: refusing oversized arm set packet ({} > {MAX_ARM_SET_PACKET_BYTES} bytes)",
                                payload.len()
                            ));
                            return 1;
                        }
                        handle_arm_set(payload);
                        return 1;
                    }
                    POLICY_MINOR => {
                        if payload.len() > MAX_POLICY_PACKET_BYTES {
                            crate::runtime::log::global_always(&format!(
                                "ServerLink: refusing oversized policy packet ({} > {MAX_POLICY_PACKET_BYTES} bytes)",
                                payload.len()
                            ));
                            return 1;
                        }
                        if let Some(cb) =
                            unsafe { crate::services::read_trampoline::<PolicyApplyCb>(&POLICY_APPLY_CB) }
                        {
                            unsafe { cb(payload.as_ptr(), payload.len()) };
                        }
                        return 1;
                    }
                    _ => {}
                }
            }
        }
        crate::services::hud::inventory::observe_inbound_packet(bytes);
        crate::services::hud::store::observe_inbound_packet(bytes);
        crate::services::hud::transfer::observe_inbound_packet(bytes);
        crate::services::hud::keep::observe_inbound_packet(bytes);
    }
    if let Some(orig) = unsafe { crate::services::read_trampoline::<HandleServerToPlayerMessageFn>(&ORIG_INBOUND) } {
        unsafe { orig(self_ptr, data, size) }
    } else {
        1
    }
}

pub struct HotkeyServerLinkRustService;

impl RustService for HotkeyServerLinkRustService {
    fn name(&self) -> &'static str {
        "HotkeyServerLinkService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if !crate::services::require_syms(
            ctx,
            &crate::services::hotkeys::handshake::REQUIRED_SYMS,
            "HotkeyServerLinkService",
        ) {
            return Err("missing required hotkey engine symbol");
        }
        let Some(orig) = (unsafe { ctx.hooks.install_handle_server_to_player_message(on_inbound) }) else {
            return Err("failed to hook HandleServerToPlayerMessage");
        };
        ORIG_INBOUND.store(orig as *const () as *mut c_void, Ordering::Release);
        Ok(())
    }
}
