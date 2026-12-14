use cx_core::services::sshsig::{self, SshSigErr};

use crate::{bytes_from_raw, bytes_from_raw_mut};

/// C ABI result for `cxrs_sshsig_parse`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct NativeSshSig {
    pub pubkey: [u8; 32],
    pub sig: [u8; 64],
    pub reserved_len: usize,
    pub diag_len: usize,
    pub err: u8,
}

impl Default for NativeSshSig {
    fn default() -> Self {
        Self {
            pubkey: [0u8; 32],
            sig: [0u8; 64],
            reserved_len: 0,
            diag_len: 0,
            err: 0,
        }
    }
}

/// Base64-decode and validate an `ssh-ed25519` public key blob.
/// Writes the raw decoded blob into `blob_out` (length into `*blob_len`) and the 32-byte key into `pk_out`.
/// Returns `1` on success, `0` if invalid.
///
/// # Safety
/// `pk_out` and `blob_len` must be non-null; slices must be valid for their lengths when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ssh_parse_key_b64(
    b64: *const u8,
    b64_len: usize,
    blob_out: *mut u8,
    blob_cap: usize,
    blob_len: *mut usize,
    pk_out: *mut u8,
) -> i32 {
    if pk_out.is_null() || blob_len.is_null() {
        return 0;
    }
    let src = unsafe { bytes_from_raw(b64, b64_len) };
    let dst = unsafe { bytes_from_raw_mut(blob_out, blob_cap) };
    let mut pk = [0u8; 32];
    match sshsig::parse_ed25519_key_b64(src, dst, &mut pk) {
        Some(n) => {
            unsafe {
                core::ptr::copy_nonoverlapping(pk.as_ptr(), pk_out, 32);
                blob_len.write(n);
            }
            1
        }
        None => 0,
    }
}

/// Unarmor and parse an OpenSSH `SSHSIG` v1 signature block into `*out`.
/// Returns `1` on success, `0` on failure (with `out.err` and optional `diag_out` populated).
///
/// # Safety
/// `out` must be non-null; all slices must be valid for their lengths when non-zero and non-overlapping.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sshsig_parse(
    armored: *const u8,
    armored_len: usize,
    ns: *const u8,
    ns_len: usize,
    reserved_out: *mut u8,
    reserved_cap: usize,
    diag_out: *mut u8,
    diag_cap: usize,
    out: *mut NativeSshSig,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let arm = unsafe { bytes_from_raw(armored, armored_len) };
    let ns_slice = unsafe { bytes_from_raw(ns, ns_len) };
    let res_buf = unsafe { bytes_from_raw_mut(reserved_out, reserved_cap) };
    let diag_buf = unsafe { bytes_from_raw_mut(diag_out, diag_cap) };

    match sshsig::parse_sshsig_armored(arm, ns_slice, res_buf, diag_buf) {
        Ok(p) => {
            unsafe {
                out.write(NativeSshSig {
                    pubkey: p.pubkey,
                    sig: p.sig,
                    reserved_len: p.reserved_len,
                    diag_len: 0,
                    err: SshSigErr::Ok as u8,
                });
            }
            1
        }
        Err((err, diag_len)) => {
            let safe_diag = match err {
                SshSigErr::BadNamespace | SshSigErr::BadHash => diag_len.min(diag_buf.len()),
                _ => 0,
            };
            unsafe {
                out.write(NativeSshSig {
                    pubkey: [0u8; 32],
                    sig: [0u8; 64],
                    reserved_len: 0,
                    diag_len: safe_diag,
                    err: err as u8,
                });
            }
            0
        }
    }
}

/// Frame the signed `SSHSIG` payload into caller-owned `out`.
/// Returns byte length written, or `0` if `out` is too small or `digest` is null.
///
/// # Safety
/// `digest` must be valid for 64 bytes; other slices must be valid for their lengths when non-zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sshsig_frame(
    ns: *const u8,
    ns_len: usize,
    reserved: *const u8,
    reserved_len: usize,
    digest: *const u8,
    out: *mut u8,
    out_cap: usize,
) -> usize {
    if digest.is_null() {
        return 0;
    }
    let ns_slice = unsafe { bytes_from_raw(ns, ns_len) };
    let res_slice = unsafe { bytes_from_raw(reserved, reserved_len) };
    let mut dig = [0u8; 64];
    unsafe { core::ptr::copy_nonoverlapping(digest, dig.as_mut_ptr(), 64) };
    let out_buf = unsafe { bytes_from_raw_mut(out, out_cap) };
    sshsig::frame_signed_payload(ns_slice, res_slice, &dig, out_buf).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn ffi_sshsig_null_safe() {
        let mut out = NativeSshSig::default();
        assert_eq!(
            unsafe {
                cxrs_sshsig_parse(ptr::null(), 0, b"cx-update".as_ptr(), 9, ptr::null_mut(), 0, ptr::null_mut(), 0, &mut out)
            },
            0
        );
        assert_eq!(out.err, SshSigErr::NotArmor as u8);

        let dig = [0u8; 64];
        let mut framed = [0u8; 128];
        let n = unsafe {
            cxrs_sshsig_frame(b"cx-update".as_ptr(), 9, ptr::null(), 0, dig.as_ptr(), framed.as_mut_ptr(), framed.len())
        };
        assert_eq!(n, 101);
    }
}
