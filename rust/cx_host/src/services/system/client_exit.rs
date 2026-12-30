//! Pure-Rust shutdown + Linux crash-handler lifecycle service (`managed/Services/ClientExit.cs`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

use crate::engine::engine_gen::fns::{CrashHandlerLinuxFn, RiShutdownFn, client_quit};
use crate::runtime::service::{HostContext, RustService};

pub type QuitCb = unsafe extern "C" fn();
pub type CrashSetOrigCb = unsafe extern "C" fn(orig_addr: usize);
pub type CrashQuittingCb = unsafe extern "C" fn();

static ORIG_SHUTDOWN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ON_QUIT_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CRASH_THUNK_ADDR: AtomicUsize = AtomicUsize::new(0);
static CRASH_SET_ORIG_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CRASH_QUITTING_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

pub fn configure(
    on_quit: Option<QuitCb>,
    crash_thunk_addr: usize,
    crash_set_orig: Option<CrashSetOrigCb>,
    crash_quitting: Option<CrashQuittingCb>,
) {
    crate::services::store_opt_fn(&ON_QUIT_CB, on_quit);
    CRASH_THUNK_ADDR.store(crash_thunk_addr, Ordering::Release);
    crate::services::store_opt_fn(&CRASH_SET_ORIG_CB, crash_set_orig);
    crate::services::store_opt_fn(&CRASH_QUITTING_CB, crash_quitting);
}

unsafe extern "C" fn on_shutdown(final_flag: i32) {
    crate::runtime::log::global_always("ClientExit: the renderer shuts down -- the client is quitting");
    if cfg!(target_os = "linux")
        && let Some(quitting) = unsafe { crate::services::read_trampoline::<CrashQuittingCb>(&CRASH_QUITTING_CB) }
    {
        unsafe { quitting() };
    }
    if let Some(quit) = unsafe { crate::services::read_trampoline::<QuitCb>(&ON_QUIT_CB) } {
        unsafe { quit() };
    }
    if let Some(orig) = unsafe { crate::services::read_trampoline::<RiShutdownFn>(&ORIG_SHUTDOWN) } {
        unsafe { orig(final_flag) };
    }
}

/// Asks the client to quit: the main loop ends after this frame, and [`on_shutdown`] saves what a quit saves. False
/// where the engine's `Quit()` did not resolve. Game thread.
pub fn request_quit() -> bool {
    let Some(quit) = client_quit() else {
        crate::runtime::log::global_always("ClientExit: the engine's Quit() did not resolve, so CX cannot close the client");
        return false;
    };
    crate::runtime::log::global_always("ClientExit: CX was asked to quit the client");
    unsafe { quit() };
    true
}

pub struct ClientExitRustService;

impl RustService for ClientExitRustService {
    fn name(&self) -> &'static str {
        "ClientExit"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        match unsafe { ctx.hooks.install_ri_shutdown(on_shutdown) } {
            Some(orig) => {
                ORIG_SHUTDOWN.store(orig as *const () as *mut c_void, Ordering::Release);
            }
            None => {
                ctx.log.always(
                    "ClientExit: RenderInterface::Shutdown did not hook -- the Vulkan swapchain outlives the window at exit",
                );
            }
        }

        if cfg!(target_os = "linux") {
            let thunk_addr = CRASH_THUNK_ADDR.load(Ordering::Acquire);
            let orig_addr = if thunk_addr != 0 {
                let thunk: CrashHandlerLinuxFn = unsafe {
                    core::mem::transmute::<*const (), CrashHandlerLinuxFn>(
                        core::ptr::with_exposed_provenance::<()>(thunk_addr),
                    )
                };
                match unsafe { ctx.hooks.install_crash_handler_linux(thunk) } {
                    Some(orig) => orig as usize,
                    None => 0,
                }
            } else {
                0
            };
            if let Some(set_orig) =
                unsafe { crate::services::read_trampoline::<CrashSetOrigCb>(&CRASH_SET_ORIG_CB) }
            {
                unsafe { set_orig(orig_addr) };
            }
            if orig_addr == 0 {
                ctx.log.always(
                    "ClientExit: the engine's crash handler did not hook -- a crash inside it can leave the client spinning",
                );
            }
        }
        Ok(())
    }
}
