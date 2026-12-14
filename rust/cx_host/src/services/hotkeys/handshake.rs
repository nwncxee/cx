//! Pure-Rust login handshake service (`managed/Services/Hotkeys/HotkeyHandshakeService.cs`).

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::HandleServerToPlayerLoginFn;
use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::{LazyGlobal, SpinMutex};

pub type LoginAcceptedCb = unsafe extern "C" fn(msg: isize);

static ORIG_LOGIN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ACCEPTED_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ABUSE_CONTACT: LazyGlobal<SpinMutex<Vec<u8>>> = LazyGlobal::new();

pub(crate) const REQUIRED_SYMS: [SymId; 14] = [
    SymId::HandleServerToPlayerMessage,
    SymId::HandleServerToPlayerLogin,
    SymId::SendPlayerToServerMessage,
    SymId::SendDeviceAdvertiseProperty,
    SymId::OkCancelCtor,
    SymId::OkCancelActivate,
    SymId::GuiMan,
    SymId::OperatorNew,
    SymId::HandleWMKeyDown,
    SymId::WinMessageHandler,
    SymId::ExoInput,
    SymId::GetKeyboardMode,
    SymId::SdlGetModState,
    SymId::SdlGetKeyName,
];

fn contact() -> &'static SpinMutex<Vec<u8>> {
    ABUSE_CONTACT.get_or_init(|| SpinMutex::new(Vec::new()))
}

pub fn set_accepted_callback(cb: Option<LoginAcceptedCb>) {
    let p = match cb {
        Some(f) => f as *const () as *mut c_void,
        None => core::ptr::null_mut(),
    };
    ACCEPTED_CB.store(p, Ordering::Release);
}

pub fn set_abuse_contact(bytes: &[u8]) {
    let mut g = contact().lock();
    g.clear();
    g.extend_from_slice(bytes);
}

unsafe extern "C" fn on_login(msg: isize, subcmd: u8) -> u32 {
    crate::engine::client_api::set_live_message(core::ptr::with_exposed_provenance_mut(msg as usize));
    let orig_p = ORIG_LOGIN.load(Ordering::Acquire);
    let r = if !orig_p.is_null() {
        let orig: HandleServerToPlayerLoginFn =
            unsafe { core::mem::transmute::<*const (), HandleServerToPlayerLoginFn>(orig_p as *const ()) };
        unsafe { orig(msg, subcmd) }
    } else {
        1
    };
    if subcmd == 5 {
        crate::runtime::hotkey_store::begin_session();
        let cb_p = ACCEPTED_CB.load(Ordering::Acquire);
        if cb_p.is_null() {
            crate::runtime::policy::clear();
        }
        crate::engine::client_api::advertise_device_property(
            core::ptr::with_exposed_provenance_mut(msg as usize),
            b"CX_ENABLED",
            1,
        );
        if !cb_p.is_null() {
            let cb: LoginAcceptedCb =
                unsafe { core::mem::transmute::<*const (), LoginAcceptedCb>(cb_p as *const ()) };
            unsafe { cb(msg) };
        }
        if crate::engine::symbols::resolve_sym(SymId::SendDeviceAdvertiseProperty) > 0 {
            let contact_bytes = contact().lock().clone();
            if !contact_bytes.is_empty() {
                crate::engine::client_api::send_ascii(0x36, 0x46, &contact_bytes);
            }
            crate::runtime::log::global_info(
                "Handshake: advertised extender + abuse contact (no key list -- consent is per-server via token)",
            );
        }
    }
    r
}

pub struct HotkeyHandshakeRustService;

impl RustService for HotkeyHandshakeRustService {
    fn name(&self) -> &'static str {
        "HotkeyHandshakeService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        for &sym in &REQUIRED_SYMS {
            if ctx.symbols.resolve(ctx.builds, sym) <= 0 {
                ctx.log.always(
                    "HotkeyHandshakeService: standing down as a unit -- required engine symbol unresolved",
                );
                return Err("missing required hotkey engine symbol");
            }
        }
        let Some(orig) = (unsafe { ctx.hooks.install_handle_server_to_player_login(on_login) }) else {
            return Err("failed to hook HandleServerToPlayerLogin");
        };
        ORIG_LOGIN.store(orig as *const () as *mut c_void, Ordering::Release);
        Ok(())
    }
}
