//! Live pure-Rust `RustService` for release-notice verification & update checks
//! (`managed/Services/Update/{UpdateService, UpdateManifest, UpdateNotice, SshSig}.cs`),
//! calling `cx_core::sshsig`, `cx_core::update_notice`, and `cx_core::service_closure_core` directly.

use alloc::vec::Vec;

use cx_core::framework::service_closure::{
    UPDATE_CHANNEL_LINUX, UPDATE_CHANNEL_WINDOWS, UPDATE_CONSENT_YES, UPDATE_GATE_CLEAR,
    UPDATE_GATE_PUBLISH_BADGE, UPDATE_GATE_PUBLISH_SILENT, trim_ascii_bounds,
    update_key_match_index, update_notice_gate, update_os_channel, update_version_beyond_mark,
};
use cx_core::services::sshsig::{
    ED25519_KEY_TYPE, SshSigErr, frame_signed_payload, parse_ed25519_key_b64,
    parse_sshsig_armored,
};
use cx_core::services::update_notice::{ParsedManifest, is_newer, parse_manifest};

use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::{LazyGlobal, SpinMutex};

/// Error code extensions returned by [`verify_sshsig`] beyond [`SshSigErr`] (`1..=7`).
pub const VERIFY_ERR_UNKNOWN_KEY: u8 = 8;
pub const VERIFY_ERR_BAD_SIG: u8 = 9;
pub const VERIFY_ERR_FRAME_FAIL: u8 = 10;

/// Crypto primitives injected from `cxsig` (Monocypher) by the caller so `cx_host` and `cx_ffi`
/// remain testable and Miri-verifiable without linking external C crypto libraries.
pub type Sha512Fn = unsafe extern "C" fn(hash_out: *mut u8, msg: *const u8, msg_len: usize);
pub type Ed25519CheckFn =
    unsafe extern "C" fn(sig: *const u8, pk: *const u8, msg: *const u8, msg_len: usize) -> i32;

/// One parsed release-signing key from `allowed_signers`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedReleaseKey {
    pub name: Vec<u8>,
    pub pubkey: [u8; 32],
    pub blob: Vec<u8>,
}

/// Result of verifying and evaluating a signed update manifest against running/muted/seen state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateCheckOutcome {
    /// One of `UPDATE_GATE_*`.
    pub gate: u8,
    /// `0` when signature verified cleanly, else `SshSigErr` (`1..=7`) or `VERIFY_ERR_*` (`8..=10`).
    pub sig_err: u8,
    /// Optional diagnostic bytes (bad namespace or hash name).
    pub sig_diag: Vec<u8>,
    /// Signer principal name when signature verified.
    pub signer: Vec<u8>,
    /// Parsed manifest when signature verified and manifest parsed cleanly.
    pub manifest: Option<ParsedManifest>,
}

struct UpdateHostState {
    initialized: bool,
    os_channel: u8,
    trusted_keys: Vec<TrustedReleaseKey>,
}

impl UpdateHostState {
    const fn new() -> Self {
        Self {
            initialized: false,
            os_channel: if cfg!(target_os = "windows") {
                UPDATE_CHANNEL_WINDOWS
            } else {
                UPDATE_CHANNEL_LINUX
            },
            trusted_keys: Vec::new(),
        }
    }
}

static STATE: LazyGlobal<SpinMutex<UpdateHostState>> = LazyGlobal::new();

#[inline]
fn state() -> &'static SpinMutex<UpdateHostState> {
    STATE.get_or_init(|| SpinMutex::new(UpdateHostState::new()))
}

/// Live `RustService` owning trusted release keys and release-notice verification state.
pub struct UpdateRustService {
    pub is_windows: bool,
}

impl Default for UpdateRustService {
    fn default() -> Self {
        Self {
            is_windows: cfg!(target_os = "windows"),
        }
    }
}

impl RustService for UpdateRustService {
    fn name(&self) -> &'static str {
        "UpdateService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let ch = update_os_channel(self.is_windows);
        {
            let mut g = state().lock();
            g.initialized = true;
            g.os_channel = ch;
        }
        ctx.log.info("UpdateService: Rust verification host armed");
        Ok(())
    }
}

/// Parse all `<principal> ssh-ed25519 <base64>` lines from an `allowed_signers` buffer via
/// `cx_core::services::sshsig::parse_ed25519_key_b64`.
pub fn parse_allowed_signers(text: &[u8]) -> Vec<TrustedReleaseKey> {
    let mut keys = Vec::new();
    let mut pos = 0usize;
    let n = text.len();
    while pos < n {
        let mut end = pos;
        while end < n && text[end] != b'\n' {
            end += 1;
        }
        let line = &text[pos..end];
        pos = if end < n { end + 1 } else { n };

        let (lo, hi) = trim_ascii_bounds(line);
        if lo >= hi || line[lo] == b'#' {
            continue;
        }
        let trimmed = &line[lo..hi];
        let mut fields = [&[][..]; 3];
        let mut nf = 0usize;
        let mut i = 0usize;
        while i < trimmed.len() && nf < 3 {
            while i < trimmed.len() && trimmed[i] == b' ' {
                i += 1;
            }
            if i >= trimmed.len() {
                break;
            }
            let start = i;
            while i < trimmed.len() && trimmed[i] != b' ' {
                i += 1;
            }
            fields[nf] = &trimmed[start..i];
            nf += 1;
        }
        if nf < 3 || fields[1] != ED25519_KEY_TYPE {
            continue;
        }
        let mut blob_buf = [0u8; 256];
        let mut pk = [0u8; 32];
        if let Some(blob_len) = parse_ed25519_key_b64(fields[2], &mut blob_buf, &mut pk) {
            keys.push(TrustedReleaseKey {
                name: fields[0].to_vec(),
                pubkey: pk,
                blob: blob_buf[..blob_len].to_vec(),
            });
        }
    }
    keys
}

/// Load and store the built-in `allowed_signers` key set in the Rust host state.
pub fn load_trusted_signers(text: &[u8]) -> usize {
    let parsed = parse_allowed_signers(text);
    let count = parsed.len();
    state().lock().trusted_keys = parsed;
    count
}

/// Current number of trusted release keys held in host state.
pub fn trusted_signer_count() -> usize {
    state().lock().trusted_keys.len()
}

/// Snapshot of whether [`UpdateRustService`] initialized and its active OS channel tag.
pub fn host_status() -> (bool, u8) {
    let g = state().lock();
    (g.initialized, g.os_channel)
}

/// Verify an armored OpenSSH signature (`SSHSIG` v1, `sha512`, `ssh-ed25519`) against `keys`.
/// Returns `Ok(signer_name)` on success or `Err((err_code, diag_bytes))` on failure.
pub fn verify_sshsig(
    message: &[u8],
    armored: &[u8],
    namespace: &[u8],
    keys: &[TrustedReleaseKey],
    sha512: Sha512Fn,
    ed25519_check: Ed25519CheckFn,
) -> Result<Vec<u8>, (u8, Vec<u8>)> {
    let mut reserved = [0u8; 256];
    let mut diag = [0u8; 128];
    let parsed = match parse_sshsig_armored(armored, namespace, &mut reserved, &mut diag) {
        Ok(p) => p,
        Err((err, diag_len)) => {
            let safe_len = match err {
                SshSigErr::BadNamespace | SshSigErr::BadHash => diag_len.min(diag.len()),
                _ => 0,
            };
            return Err((err as u8, diag[..safe_len].to_vec()));
        }
    };

    let mut raw_pks: Vec<[u8; 32]> = Vec::with_capacity(keys.len());
    for k in keys {
        raw_pks.push(k.pubkey);
    }
    let Some(key_idx) = update_key_match_index(&parsed.pubkey, &raw_pks) else {
        return Err((VERIFY_ERR_UNKNOWN_KEY, Vec::new()));
    };

    let mut digest = [0u8; 64];
    unsafe { sha512(digest.as_mut_ptr(), message.as_ptr(), message.len()) };

    let mut framed = [0u8; 512];
    let Some(framed_len) = frame_signed_payload(
        namespace,
        &reserved[..parsed.reserved_len],
        &digest,
        &mut framed,
    ) else {
        return Err((VERIFY_ERR_FRAME_FAIL, Vec::new()));
    };

    let ok = unsafe {
        ed25519_check(
            parsed.sig.as_ptr(),
            parsed.pubkey.as_ptr(),
            framed.as_ptr(),
            framed_len,
        )
    };
    if ok != 0 {
        return Err((VERIFY_ERR_BAD_SIG, Vec::new()));
    }
    Ok(keys[key_idx].name.clone())
}

/// Full update-notice evaluation pipeline:
/// verifies signature via `cx_core::sshsig` + `verify_sshsig`, parses manifest via
/// `cx_core::services::update_notice::parse_manifest`, checks semver ordering & muted/seen marks,
/// and returns the Verus-verified `update_notice_gate` decision.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_release_notice(
    consent: u8,
    message: &[u8],
    armored_sig: &[u8],
    namespace: &[u8],
    running: &[u8],
    muted: &[u8],
    seen: &[u8],
    keys: &[TrustedReleaseKey],
    sha512: Sha512Fn,
    ed25519_check: Ed25519CheckFn,
) -> UpdateCheckOutcome {
    if consent != UPDATE_CONSENT_YES {
        let gate = update_notice_gate(consent, false, false, false, false, false);
        return UpdateCheckOutcome {
            gate,
            sig_err: 0,
            sig_diag: Vec::new(),
            signer: Vec::new(),
            manifest: None,
        };
    }

    let signer = match verify_sshsig(message, armored_sig, namespace, keys, sha512, ed25519_check) {
        Ok(name) => name,
        Err((err, diag)) => {
            return UpdateCheckOutcome {
                gate: UPDATE_GATE_CLEAR,
                sig_err: err,
                sig_diag: diag,
                signer: Vec::new(),
                manifest: None,
            };
        }
    };

    let Some(manifest) = parse_manifest(message) else {
        return UpdateCheckOutcome {
            gate: UPDATE_GATE_CLEAR,
            sig_err: 0,
            sig_diag: Vec::new(),
            signer,
            manifest: None,
        };
    };

    let newer = is_newer(&manifest.version, running);
    let beyond_muted = update_version_beyond_mark(&manifest.version, muted);
    let beyond_seen = update_version_beyond_mark(&manifest.version, seen);
    let gate = update_notice_gate(consent, true, true, newer, beyond_muted, beyond_seen);
    debug_assert!(
        gate == UPDATE_GATE_CLEAR
            || gate == UPDATE_GATE_PUBLISH_SILENT
            || gate == UPDATE_GATE_PUBLISH_BADGE
    );

    UpdateCheckOutcome {
        gate,
        sig_err: 0,
        sig_diag: Vec::new(),
        signer,
        manifest: Some(manifest),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::platform::image::ImageIdentity;
    use crate::runtime::service::HostRuntime;
    use cx_core::framework::service_closure::{UPDATE_CONSENT_ASK, UPDATE_GATE_ASK_BADGE};

    unsafe extern "C" fn mock_sha512(out: *mut u8, msg: *const u8, len: usize) {
        let mut h = [0u8; 64];
        let s = if msg.is_null() || len == 0 {
            &[]
        } else {
            unsafe { core::slice::from_raw_parts(msg, len) }
        };
        for (i, &b) in s.iter().enumerate() {
            h[i % 64] ^= b;
        }
        unsafe { core::ptr::copy_nonoverlapping(h.as_ptr(), out, 64) };
    }

    unsafe extern "C" fn mock_ed25519_ok(
        sig: *const u8,
        _pk: *const u8,
        _msg: *const u8,
        _len: usize,
    ) -> i32 {
        // Accept iff first byte of sig is 0xAA.
        if unsafe { *sig } == 0xAA { 0 } else { -1 }
    }

    fn build_armor_blob(pk: &[u8; 32], sig: &[u8; 64], ns: &[u8]) -> Vec<u8> {
        fn push_str(dst: &mut Vec<u8>, s: &[u8]) {
            dst.extend_from_slice(&(s.len() as u32).to_be_bytes());
            dst.extend_from_slice(s);
        }
        let mut pk_blob = Vec::new();
        push_str(&mut pk_blob, b"ssh-ed25519");
        push_str(&mut pk_blob, pk);
        let mut sig_blob = Vec::new();
        push_str(&mut sig_blob, b"ssh-ed25519");
        push_str(&mut sig_blob, sig);

        let mut raw = Vec::new();
        raw.extend_from_slice(b"SSHSIG");
        raw.extend_from_slice(&1u32.to_be_bytes());
        push_str(&mut raw, &pk_blob);
        push_str(&mut raw, ns);
        push_str(&mut raw, b"");
        push_str(&mut raw, b"sha512");
        push_str(&mut raw, &sig_blob);

        let b64 = b64_encode(&raw);
        let mut out = Vec::new();
        out.extend_from_slice(b"-----BEGIN SSH SIGNATURE-----\n");
        out.extend_from_slice(&b64);
        out.extend_from_slice(b"\n-----END SSH SIGNATURE-----\n");
        out
    }

    fn b64_encode(inp: &[u8]) -> Vec<u8> {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::with_capacity((inp.len() + 2) / 3 * 4);
        let mut i = 0usize;
        while i < inp.len() {
            let b0 = inp[i];
            let b1 = if i + 1 < inp.len() { inp[i + 1] } else { 0 };
            let b2 = if i + 2 < inp.len() { inp[i + 2] } else { 0 };
            out.push(T[(b0 >> 2) as usize]);
            out.push(T[(((b0 & 3) << 4) | (b1 >> 4)) as usize]);
            out.push(if i + 1 < inp.len() { T[(((b1 & 0xF) << 2) | (b2 >> 6)) as usize] } else { b'=' });
            out.push(if i + 2 < inp.len() { T[(b2 & 0x3F) as usize] } else { b'=' });
            i += 3;
        }
        out
    }

    #[test]
    fn update_rust_service_and_release_evaluation() {
        let id = ImageIdentity {
            key: alloc::string::String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        let mut rt = HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        );
        let mut svc = UpdateRustService { is_windows: false };
        assert_eq!(rt.init_services(&mut [&mut svc], &NullLogSink), 1);
        assert_eq!(host_status(), (true, UPDATE_CHANNEL_LINUX));

        let pk = [0x42u8; 32];
        let mut pk_blob = Vec::new();
        pk_blob.extend_from_slice(&11u32.to_be_bytes());
        pk_blob.extend_from_slice(b"ssh-ed25519");
        pk_blob.extend_from_slice(&32u32.to_be_bytes());
        pk_blob.extend_from_slice(&pk);
        let mut signers_txt = Vec::new();
        signers_txt.extend_from_slice(b"# comment\nrelease-key ssh-ed25519 ");
        signers_txt.extend_from_slice(&b64_encode(&pk_blob));
        signers_txt.push(b'\n');

        let keys = parse_allowed_signers(&signers_txt);
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].name, b"release-key");
        assert_eq!(load_trusted_signers(&signers_txt), 1);
        assert_eq!(trusted_signer_count(), 1);

        let manifest = b"cx-update 1\nversion v0.15.0\nchange fast\n";
        let mut good_sig = [0u8; 64];
        good_sig[0] = 0xAA;
        let armor = build_armor_blob(&pk, &good_sig, b"cx-update");

        let ask = evaluate_release_notice(
            UPDATE_CONSENT_ASK, manifest, &armor, b"cx-update", b"v0.14.0", b"", b"",
            &keys, mock_sha512, mock_ed25519_ok,
        );
        assert_eq!(ask.gate, UPDATE_GATE_ASK_BADGE);

        let pub_badge = evaluate_release_notice(
            UPDATE_CONSENT_YES, manifest, &armor, b"cx-update", b"v0.14.0", b"", b"",
            &keys, mock_sha512, mock_ed25519_ok,
        );
        assert_eq!(pub_badge.gate, UPDATE_GATE_PUBLISH_BADGE);
        assert_eq!(pub_badge.signer, b"release-key");
        assert_eq!(pub_badge.manifest.as_ref().unwrap().version, b"v0.15.0");

        let seen_same = evaluate_release_notice(
            UPDATE_CONSENT_YES, manifest, &armor, b"cx-update", b"v0.14.0", b"", b"v0.15.0",
            &keys, mock_sha512, mock_ed25519_ok,
        );
        assert_eq!(seen_same.gate, UPDATE_GATE_PUBLISH_SILENT);

        let bad_sig = [0x11u8; 64];
        let bad_armor = build_armor_blob(&pk, &bad_sig, b"cx-update");
        let rejected = evaluate_release_notice(
            UPDATE_CONSENT_YES, manifest, &bad_armor, b"cx-update", b"v0.14.0", b"", b"",
            &keys, mock_sha512, mock_ed25519_ok,
        );
        assert_eq!(rejected.gate, UPDATE_GATE_CLEAR);
        assert_eq!(rejected.sig_err, VERIFY_ERR_BAD_SIG);
    }
}
