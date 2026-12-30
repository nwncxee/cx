//! Remembers which character of a server's vault the player logged in with (`PlayerIdentity.cs` keys saved data by it).

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use cx_core::services::login_identity::{LOGIN_MAJOR, Login, MAX_FILE, read};

use crate::engine::engine_gen::{SymId, fns};
use crate::platform::native::{MAX_EXO_LEN, destroy_exo_string, read_exo_bytes};
use crate::platform::sync::SpinMutex;
use crate::runtime::service::{HostContext, RustService};
use crate::services::{live_internal, read_slot, require_syms};

const CHAIN_PRIORITY: i32 = 50;

static SEND_NEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static APP_MGR: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static STATE: SpinMutex<LoginIdentityState> = SpinMutex::new(LoginIdentityState::new());

struct LoginIdentityState {
    file: [u8; MAX_FILE],
    len: usize,
    /// The server the login went to. Leaving it sends nothing this hook sees, so the file counts only there.
    server: Vec<u8>,
}

impl LoginIdentityState {
    const fn new() -> Self {
        Self { file: [0; MAX_FILE], len: 0, server: Vec::new() }
    }

    fn sent(&mut self, login: Login<'_>, server: &[u8]) {
        let file = match login {
            Login::Unchanged => return,
            // with no address there is nothing to tell this server from the next game by
            Login::Vault(file) if !server.is_empty() => file,
            Login::Vault(_) | Login::Other => &[],
        };
        self.len = file.len().min(MAX_FILE);
        self.file[..self.len].copy_from_slice(&file[..self.len]);
        self.server.clear();
        self.server.extend_from_slice(server);
    }

    fn file_on(&self, server: &[u8]) -> &[u8] {
        if self.server == server { &self.file[..self.len] } else { &[] }
    }
}

/// The vault file of the character playing on `server` (its `ip:port`), copied to `out`. 0 when the player is
/// elsewhere, or came in with a character that has none.
pub fn vault_file(server: &[u8], out: &mut [u8; MAX_FILE]) -> usize {
    let state = STATE.lock();
    let file = state.file_on(server);
    out[..file.len()].copy_from_slice(file);
    file.len()
}

/// The connected server's `ip:port`, empty when there is none.
unsafe fn server_address() -> Vec<u8> {
    let internal = unsafe { live_internal(&APP_MGR) };
    if internal.is_null() {
        return Vec::new();
    }
    let net = unsafe { internal.net_layer() };
    if net.is_null() {
        return Vec::new();
    }
    #[repr(C, align(8))]
    struct ExoBuf([u8; 16]);
    let mut exo = ExoBuf([0; 16]);
    unsafe {
        net.get_server_network_address(exo.0.as_mut_ptr().cast::<c_void>());
        let address = read_exo_bytes(exo.0.as_ptr(), MAX_EXO_LEN).0.to_vec();
        destroy_exo_string(exo.0.as_mut_ptr().cast::<c_void>());
        address
    }
}

unsafe extern "C" fn on_send(msg: isize, major: u8, minor: u8, buf: *mut u8, len: u32) -> i32 {
    if major == LOGIN_MAJOR {
        let bytes = if buf.is_null() {
            &[][..]
        } else {
            unsafe { core::slice::from_raw_parts(buf.cast_const(), len as usize) }
        };
        let login = read(minor, bytes);
        if login != Login::Unchanged {
            let server = unsafe { server_address() };
            STATE.lock().sent(login, &server);
        }
    }
    match unsafe { read_slot::<fns::SendPlayerToServerMessageFn>(&SEND_NEXT) } {
        Some(next) => unsafe { next(msg, major, minor, buf, len) },
        None => 0,
    }
}

pub struct LoginIdentityRustService;

impl RustService for LoginIdentityRustService {
    fn name(&self) -> &'static str {
        "LoginIdentityService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let needs = [SymId::SendPlayerToServerMessage, SymId::GetServerNetworkAddress, SymId::AppManager];
        if !require_syms(ctx, &needs, "LoginIdentityService") {
            return Err("missing required login engine symbol");
        }
        let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
        APP_MGR.store(core::ptr::with_exposed_provenance_mut(app_mgr as usize), Ordering::Release);
        let next = ctx.hooks.chain_sym(
            SymId::SendPlayerToServerMessage,
            on_send as *const () as usize as isize,
            CHAIN_PRIORITY,
        );
        SEND_NEXT.store(next.cast::<c_void>(), Ordering::Release);
        if next.is_null() {
            return Err("failed to chain SendPlayerToServerMessage");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &[u8] = b"203.0.113.7:5121";

    #[test]
    fn the_file_counts_only_on_the_server_it_was_sent_to() {
        let mut s = LoginIdentityState::new();
        assert_eq!(s.file_on(HERE), b"");
        s.sent(Login::Vault(b"annasmith"), HERE);
        assert_eq!(s.file_on(HERE), b"annasmith");
        assert_eq!(s.file_on(b"203.0.113.7:5122"), b"");
        assert_eq!(s.file_on(b""), b"", "a game with no server");
    }

    #[test]
    fn the_next_character_replaces_it() {
        let mut s = LoginIdentityState::new();
        s.sent(Login::Vault(b"annasmith"), HERE);
        s.sent(Login::Unchanged, HERE);
        assert_eq!(s.file_on(HERE), b"annasmith", "back in with the same character");
        s.sent(Login::Vault(b"bob"), HERE);
        assert_eq!(s.file_on(HERE), b"bob");
        s.sent(Login::Other, HERE);
        assert_eq!(s.file_on(HERE), b"", "a character with no file");
    }

    #[test]
    fn a_login_with_no_address_is_not_remembered() {
        let mut s = LoginIdentityState::new();
        s.sent(Login::Vault(b"annasmith"), b"");
        assert_eq!(s.file_on(b""), b"");
    }
}
