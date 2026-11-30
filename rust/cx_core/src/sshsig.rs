//! Pure OpenSSH `SSHSIG` v1 armor/wire parser, Ed25519 key blob parser, and signed-payload framer.
//!
//! Mirrors `managed/Services/Update/SshSig.cs`. Cryptographic primitives (`SHA-512` and `Ed25519`)
//! stay in `cxsig` (Monocypher) on the caller side so all parsing/framing stays Kani- and Miri-verifiable.

pub const ED25519_KEY_TYPE: &[u8] = b"ssh-ed25519";
pub const SSHSIG_MAGIC: &[u8] = b"SSHSIG";
pub const BEGIN_ARMOR: &[u8] = b"-----BEGIN SSH SIGNATURE-----";
pub const END_ARMOR: &[u8] = b"-----END SSH SIGNATURE-----";
pub const HASH_SHA512: &[u8] = b"sha512";

/// Upper bound for decoded binary SSHSIG/key blobs (real Ed25519 blobs are < 256 bytes).
pub const MAX_BLOB_BYTES: usize = 4096;

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum SshSigErr {
    #[default]
    Ok = 0,
    NotArmor = 1,
    NotV1Blob = 2,
    NotEd25519Key = 3,
    BadNamespace = 4,
    BadHash = 5,
    MalformedSig = 6,
    BufferTooSmall = 7,
}

/// Decoded fields from an OpenSSH `SSHSIG` v1 blob.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ParsedSshSig {
    pub pubkey: [u8; 32],
    pub sig: [u8; 64],
    pub reserved_len: usize,
}

/// Big-endian SSH wire-format cursor; short reads latch `bad = true`.
pub struct SshReader<'a> {
    rem: &'a [u8],
    bad: bool,
}

impl<'a> SshReader<'a> {
    #[inline]
    pub const fn new(data: &'a [u8]) -> Self {
        Self { rem: data, bad: false }
    }

    #[inline]
    pub const fn is_done(&self) -> bool {
        !self.bad && self.rem.is_empty()
    }

    #[inline]
    pub fn magic(&mut self) -> bool {
        if self.bad || self.rem.len() < SSHSIG_MAGIC.len() || &self.rem[..SSHSIG_MAGIC.len()] != SSHSIG_MAGIC {
            self.bad = true;
            return false;
        }
        self.rem = &self.rem[SSHSIG_MAGIC.len()..];
        true
    }

    #[inline]
    pub fn u32_be(&mut self) -> Option<u32> {
        if self.bad || self.rem.len() < 4 {
            self.bad = true;
            return None;
        }
        let v = u32::from_be_bytes([self.rem[0], self.rem[1], self.rem[2], self.rem[3]]);
        self.rem = &self.rem[4..];
        Some(v)
    }

    #[inline]
    pub fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = self.u32_be()? as usize;
        if n > self.rem.len() {
            self.bad = true;
            return None;
        }
        let (head, tail) = self.rem.split_at(n);
        self.rem = tail;
        Some(head)
    }
}

#[inline]
fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Strict RFC 4648 base64 decode ignoring `\r` and `\n`, matching .NET `Convert.FromBase64String`.
/// Writes decoded bytes into `out` and returns the decoded length, or `None` on invalid input / overflow.
pub fn decode_base64(input: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut quad = [0u8; 4];
    let mut q = 0usize;
    let mut w = 0usize;
    let mut ended = false;

    for &b in input {
        if b == b'\n' || b == b'\r' {
            continue;
        }
        if ended {
            return None;
        }
        quad[q] = b;
        q += 1;
        if q == 4 {
            q = 0;
            let a = b64_val(quad[0])?;
            let b1 = b64_val(quad[1])?;
            let pad2 = quad[2] == b'=';
            let pad3 = quad[3] == b'=';
            if pad2 && !pad3 {
                return None;
            }
            if pad2 {
                // 1 byte out
                if w + 1 > out.len() {
                    return None;
                }
                out[w] = (a << 2) | (b1 >> 4);
                w += 1;
                ended = true;
            } else if pad3 {
                let c = b64_val(quad[2])?;
                if w + 2 > out.len() {
                    return None;
                }
                out[w] = (a << 2) | (b1 >> 4);
                out[w + 1] = (b1 << 4) | (c >> 2);
                w += 2;
                ended = true;
            } else {
                let c = b64_val(quad[2])?;
                let d = b64_val(quad[3])?;
                if w + 3 > out.len() {
                    return None;
                }
                out[w] = (a << 2) | (b1 >> 4);
                out[w + 1] = (b1 << 4) | (c >> 2);
                out[w + 2] = (c << 6) | d;
                w += 3;
            }
        }
    }
    if q != 0 {
        return None;
    }
    Some(w)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let last = haystack.len() - needle.len();
    let mut i = 0;
    while i <= last {
        if &haystack[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Extract base64-decoded payload between `-----BEGIN SSH SIGNATURE-----` and `-----END SSH SIGNATURE-----`.
pub fn unarmor(armored: &[u8], out: &mut [u8]) -> Option<usize> {
    let a = find_subslice(armored, BEGIN_ARMOR)?;
    let b = find_subslice(armored, END_ARMOR)?;
    let start = a.checked_add(BEGIN_ARMOR.len())?;
    if b < start {
        return None;
    }
    decode_base64(&armored[start..b], out)
}

/// Parse an OpenSSH `ssh-ed25519` public key wire blob (`"ssh-ed25519"` + 32-byte key).
pub fn parse_ed25519_key_blob(blob: &[u8]) -> Option<[u8; 32]> {
    let mut r = SshReader::new(blob);
    let kind = r.bytes()?;
    if kind != ED25519_KEY_TYPE {
        return None;
    }
    let pk = r.bytes()?;
    if pk.len() != 32 || !r.is_done() {
        return None;
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(pk);
    Some(out)
}

/// Base64-decode and validate an `ssh-ed25519` key blob for `ReleaseKeys.Parse`.
/// Returns the raw decoded blob length written to `blob_out` (for SHA-256 fingerprinting).
pub fn parse_ed25519_key_b64(b64: &[u8], blob_out: &mut [u8], pk_out: &mut [u8; 32]) -> Option<usize> {
    let n = decode_base64(b64, blob_out)?;
    let pk = parse_ed25519_key_blob(&blob_out[..n])?;
    *pk_out = pk;
    Some(n)
}

/// Parse a binary `SSHSIG` v1 blob.
///
/// On `BadNamespace` or `BadHash`, writes the offending field bytes into `diag_out` (truncated to
/// `diag_out.len()`) and returns its written length in the error tuple for exact caller diagnostics.
pub fn parse_sshsig_blob(
    blob: &[u8],
    expected_ns: &[u8],
    reserved_out: &mut [u8],
    diag_out: &mut [u8],
) -> Result<ParsedSshSig, (SshSigErr, usize)> {
    let mut r = SshReader::new(blob);
    if !r.magic() || r.u32_be() != Some(1) {
        return Err((SshSigErr::NotV1Blob, 0));
    }
    let pub_bytes = r.bytes().unwrap_or(&[]);
    let ns = r.bytes();
    let reserved = r.bytes();
    let hash = r.bytes();
    let sig_bytes = r.bytes().unwrap_or(&[]);

    let mut pub_r = SshReader::new(pub_bytes);
    let pub_kind = pub_r.bytes();
    let pk = pub_r.bytes();
    if pub_kind != Some(ED25519_KEY_TYPE) {
        return Err((SshSigErr::NotEd25519Key, 0));
    }
    let Some(pk) = pk else {
        return Err((SshSigErr::NotEd25519Key, 0));
    };
    if pk.len() != 32 {
        return Err((SshSigErr::NotEd25519Key, 0));
    }

    if ns != Some(expected_ns) {
        let len = copy_diag(ns.unwrap_or(&[]), diag_out);
        return Err((SshSigErr::BadNamespace, len));
    }
    if hash != Some(HASH_SHA512) {
        let len = copy_diag(hash.unwrap_or(&[]), diag_out);
        return Err((SshSigErr::BadHash, len));
    }

    let mut sig_r = SshReader::new(sig_bytes);
    let sig_kind = sig_r.bytes();
    let sig = sig_r.bytes();
    if sig_kind != Some(ED25519_KEY_TYPE) {
        return Err((SshSigErr::MalformedSig, 0));
    }
    let Some(sig) = sig else {
        return Err((SshSigErr::MalformedSig, 0));
    };
    if sig.len() != 64 || !r.is_done() {
        return Err((SshSigErr::MalformedSig, 0));
    }

    let res = reserved.unwrap_or(&[]);
    if res.len() > reserved_out.len() {
        return Err((SshSigErr::BufferTooSmall, res.len()));
    }
    reserved_out[..res.len()].copy_from_slice(res);

    let mut pk_arr = [0u8; 32];
    pk_arr.copy_from_slice(pk);
    let mut sig_arr = [0u8; 64];
    sig_arr.copy_from_slice(sig);
    Ok(ParsedSshSig {
        pubkey: pk_arr,
        sig: sig_arr,
        reserved_len: res.len(),
    })
}

fn copy_diag(src: &[u8], dst: &mut [u8]) -> usize {
    let n = src.len().min(dst.len());
    dst[..n].copy_from_slice(&src[..n]);
    n
}

/// Unarmor and parse an armored OpenSSH `SSHSIG` v1 text block.
pub fn parse_sshsig_armored(
    armored: &[u8],
    expected_ns: &[u8],
    reserved_out: &mut [u8],
    diag_out: &mut [u8],
) -> Result<ParsedSshSig, (SshSigErr, usize)> {
    let mut blob = [0u8; MAX_BLOB_BYTES];
    let Some(n) = unarmor(armored, &mut blob) else {
        return Err((SshSigErr::NotArmor, 0));
    };
    parse_sshsig_blob(&blob[..n], expected_ns, reserved_out, diag_out)
}

#[inline]
fn put_wire(out: &mut [u8], pos: &mut usize, data: &[u8]) -> Option<()> {
    let len_u32 = u32::try_from(data.len()).ok()?;
    let hdr_end = pos.checked_add(4)?;
    let end = hdr_end.checked_add(data.len())?;
    if end > out.len() {
        return None;
    }
    out[*pos..hdr_end].copy_from_slice(&len_u32.to_be_bytes());
    out[hdr_end..end].copy_from_slice(data);
    *pos = end;
    Some(())
}

/// Frame the signed `SSHSIG` payload: `"SSHSIG" || put(ns) || put(reserved) || put("sha512") || put(sha512_digest)`.
pub fn frame_signed_payload(
    namespace: &[u8],
    reserved: &[u8],
    sha512_digest: &[u8; 64],
    out: &mut [u8],
) -> Option<usize> {
    if out.len() < SSHSIG_MAGIC.len() {
        return None;
    }
    out[..SSHSIG_MAGIC.len()].copy_from_slice(SSHSIG_MAGIC);
    let mut pos = SSHSIG_MAGIC.len();
    put_wire(out, &mut pos, namespace)?;
    put_wire(out, &mut pos, reserved)?;
    put_wire(out, &mut pos, HASH_SHA512)?;
    put_wire(out, &mut pos, sha512_digest)?;
    Some(pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn wire_str(dst: &mut Vec<u8>, s: &[u8]) {
        dst.extend_from_slice(&(s.len() as u32).to_be_bytes());
        dst.extend_from_slice(s);
    }

    fn encode_b64(src: &[u8]) -> Vec<u8> {
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = Vec::new();
        let mut i = 0;
        while i + 3 <= src.len() {
            let v = ((src[i] as u32) << 16) | ((src[i + 1] as u32) << 8) | (src[i + 2] as u32);
            out.push(T[((v >> 18) & 63) as usize]);
            out.push(T[((v >> 12) & 63) as usize]);
            out.push(T[((v >> 6) & 63) as usize]);
            out.push(T[(v & 63) as usize]);
            i += 3;
        }
        let rem = src.len() - i;
        if rem == 1 {
            let v = (src[i] as u32) << 16;
            out.push(T[((v >> 18) & 63) as usize]);
            out.push(T[((v >> 12) & 63) as usize]);
            out.push(b'=');
            out.push(b'=');
        } else if rem == 2 {
            let v = ((src[i] as u32) << 16) | ((src[i + 1] as u32) << 8);
            out.push(T[((v >> 18) & 63) as usize]);
            out.push(T[((v >> 12) & 63) as usize]);
            out.push(T[((v >> 6) & 63) as usize]);
            out.push(b'=');
        }
        out
    }

    fn synth_sshsig(ns: &[u8], hash: &[u8], pk: &[u8; 32], sig: &[u8; 64], trailing: &[u8]) -> Vec<u8> {
        let mut pub_blob = Vec::new();
        wire_str(&mut pub_blob, ED25519_KEY_TYPE);
        wire_str(&mut pub_blob, pk);
        let mut sig_blob = Vec::new();
        wire_str(&mut sig_blob, ED25519_KEY_TYPE);
        wire_str(&mut sig_blob, sig);

        let mut blob = Vec::new();
        blob.extend_from_slice(SSHSIG_MAGIC);
        blob.extend_from_slice(&1u32.to_be_bytes());
        wire_str(&mut blob, &pub_blob);
        wire_str(&mut blob, ns);
        wire_str(&mut blob, b"");
        wire_str(&mut blob, hash);
        wire_str(&mut blob, &sig_blob);
        blob.extend_from_slice(trailing);

        let mut armored = Vec::new();
        armored.extend_from_slice(BEGIN_ARMOR);
        armored.push(b'\n');
        armored.extend_from_slice(&encode_b64(&blob));
        armored.push(b'\n');
        armored.extend_from_slice(END_ARMOR);
        armored
    }

    #[test]
    fn roundtrip_and_edges() {
        let pk = [0x11u8; 32];
        let sig = [0x22u8; 64];
        let mut res = [0u8; 64];
        let mut diag = [0u8; 64];

        let good = synth_sshsig(b"cx-update", b"sha512", &pk, &sig, &[]);
        let parsed = parse_sshsig_armored(&good, b"cx-update", &mut res, &mut diag).expect("valid");
        assert_eq!(parsed.pubkey, pk);
        assert_eq!(parsed.sig, sig);
        assert_eq!(parsed.reserved_len, 0);

        // Wrong namespace
        let bad_ns = synth_sshsig(b"other", b"sha512", &pk, &sig, &[]);
        let err = parse_sshsig_armored(&bad_ns, b"cx-update", &mut res, &mut diag).unwrap_err();
        assert_eq!(err.0, SshSigErr::BadNamespace);
        assert_eq!(&diag[..err.1], b"other");

        // Trailing byte refused
        let trail = synth_sshsig(b"cx-update", b"sha512", &pk, &sig, &[0xFF]);
        assert_eq!(
            parse_sshsig_armored(&trail, b"cx-update", &mut res, &mut diag).unwrap_err().0,
            SshSigErr::MalformedSig
        );

        // Missing END, bad base64, u32::MAX length prefix
        assert_eq!(parse_sshsig_armored(b"", b"cx-update", &mut res, &mut diag).unwrap_err().0, SshSigErr::NotArmor);
        assert_eq!(parse_sshsig_armored(BEGIN_ARMOR, b"cx-update", &mut res, &mut diag).unwrap_err().0, SshSigErr::NotArmor);
        let bad_len = [b'S', b'S', b'H', b'S', b'I', b'G', 0, 0, 0, 1, 0xFF, 0xFF, 0xFF, 0xFF];
        assert_eq!(parse_sshsig_blob(&bad_len, b"cx-update", &mut res, &mut diag).unwrap_err().0, SshSigErr::NotEd25519Key);

        // Framing exact length: 6 + (4+9) + (4+0) + (4+6) + (4+64) = 101
        let mut framed = [0u8; 128];
        let digest = [0xAAu8; 64];
        let flen = frame_signed_payload(b"cx-update", b"", &digest, &mut framed).expect("frame");
        assert_eq!(flen, 101);
        assert_eq!(&framed[..6], b"SSHSIG");
        assert_eq!(&framed[flen - 64..flen], &digest);
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    /// Binary wire-blob parser never panics or reads OOB on any arbitrary 48-byte input.
    #[kani::proof]
    #[kani::unwind(20)]
    fn proof_sshsig_blob_arbitrary_bytes() {
        let blob: [u8; 48] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= blob.len());
        let mut res = [0u8; 16];
        let mut diag = [0u8; 16];
        let _ = parse_sshsig_blob(&blob[..len], b"cx-update", &mut res, &mut diag);
    }

    /// Strict base64 decoder never panics or writes OOB on arbitrary bytes.
    #[kani::proof]
    #[kani::unwind(14)]
    fn proof_decode_base64_arbitrary_bytes() {
        let raw: [u8; 12] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= raw.len());
        let mut out = [0u8; 9];
        if let Some(n) = decode_base64(&raw[..len], &mut out) {
            assert!(n <= out.len());
        }
    }

    /// Key blob parser never panics on arbitrary bytes (real ssh-ed25519 blob is 51 bytes).
    #[kani::proof]
    #[kani::unwind(14)]
    fn proof_ed25519_key_blob_safe() {
        let raw: [u8; 56] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= raw.len());
        let _ = parse_ed25519_key_blob(&raw[..len]);
    }

    /// Payload framer never panics/overflows and writes exact expected length.
    #[kani::proof]
    #[kani::unwind(10)]
    fn proof_frame_signed_payload_exact() {
        let ns: [u8; 8] = kani::any();
        let ns_len: usize = kani::any();
        kani::assume(ns_len <= ns.len());
        let res: [u8; 8] = kani::any();
        let res_len: usize = kani::any();
        kani::assume(res_len <= res.len());
        let digest: [u8; 64] = kani::any();
        let mut out = [0u8; 128];
        let n = frame_signed_payload(&ns[..ns_len], &res[..res_len], &digest, &mut out);
        assert_eq!(n, Some(6 + 4 + ns_len + 4 + res_len + 4 + 6 + 4 + 64));
    }
}
