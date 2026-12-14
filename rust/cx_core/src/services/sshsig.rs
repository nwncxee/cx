//! Pure OpenSSH `SSHSIG` v1 armor/wire parser, Ed25519 key blob parser, and signed-payload framer.
//!
//! Mirrors `managed/Services/Update/SshSig.cs`. Cryptographic primitives (`SHA-512` and `Ed25519`)
//! stay in `cxsig` (Monocypher) on the caller side so all parsing/framing stays Verus-, Kani-, and
//! Miri-verifiable.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub const ED25519_KEY_TYPE: &[u8] = b"ssh-ed25519";
pub const SSHSIG_MAGIC: &[u8] = b"SSHSIG";
pub const BEGIN_ARMOR: &[u8] = b"-----BEGIN SSH SIGNATURE-----";
pub const END_ARMOR: &[u8] = b"-----END SSH SIGNATURE-----";
pub const HASH_SHA512: &[u8] = b"sha512";

/// Upper bound for decoded binary SSHSIG/key blobs (real Ed25519 blobs are < 256 bytes).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BLOB_BYTES: usize = 4096;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const MAGIC_LEN: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const HASH_LEN: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const KEY_TYPE_LEN: usize = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const BEGIN_LEN: usize = 29;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const END_LEN: usize = 27;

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

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExSshSigErr(SshSigErr);

    #[verifier::external_type_specification]
    pub struct ExParsedSshSig(ParsedSshSig);
}

/// Index-based big-endian SSH wire cursor over `[base..end]` of a slice.
struct Cursor {
    pos: usize,
    end: usize,
    bad: bool,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    struct ExCursor(Cursor);
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end,
    ensures
        r.pos == start && r.end == end && !r.bad,
))]
fn new_cursor(start: usize, end: usize) -> Cursor {
    Cursor { pos: start, end, bad: false }
}

impl Cursor {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == (!self.bad && self.pos == self.end),
    ))]
    fn is_done(&self) -> bool {
        !self.bad && self.pos == self.end
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).pos <= old(self).end && old(self).end <= data.len(),
        ensures
            final(self).pos <= final(self).end && final(self).end == old(self).end,
    ))]
    fn magic(&mut self, data: &[u8]) -> bool {
        if self.bad || self.end - self.pos < MAGIC_LEN {
            self.bad = true;
            return false;
        }
        let p = self.pos;
        let ok = data[p] == b'S'
            && data[p + 1] == b'S'
            && data[p + 2] == b'H'
            && data[p + 3] == b'S'
            && data[p + 4] == b'I'
            && data[p + 5] == b'G';
        if !ok {
            self.bad = true;
            return false;
        }
        self.pos = p + MAGIC_LEN;
        true
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).pos <= old(self).end && old(self).end <= data.len(),
        ensures
            final(self).pos <= final(self).end && final(self).end == old(self).end,
    ))]
    fn u32_be(&mut self, data: &[u8]) -> Option<u32> {
        if self.bad || self.end - self.pos < 4 {
            self.bad = true;
            return None;
        }
        let p = self.pos;
        let v = ((data[p] as u32) << 24)
            | ((data[p + 1] as u32) << 16)
            | ((data[p + 2] as u32) << 8)
            | (data[p + 3] as u32);
        self.pos = p + 4;
        Some(v)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).pos <= old(self).end && old(self).end <= data.len(),
        ensures
            final(self).pos <= final(self).end && final(self).end == old(self).end,
            r.is_some() ==> (r.unwrap().0 <= r.unwrap().1 && r.unwrap().1 <= final(self).end),
    ))]
    fn bytes_span(&mut self, data: &[u8]) -> Option<(usize, usize)> {
        let n_u32 = match self.u32_be(data) {
            Some(v) => v,
            None => return None,
        };
        let n = n_u32 as usize;
        if n > self.end - self.pos {
            self.bad = true;
            return None;
        }
        let start = self.pos;
        let finish = start + n;
        self.pos = finish;
        Some((start, finish))
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= data.len(),
    ensures
        true,
))]
fn eq_span(data: &[u8], start: usize, end: usize, expected: &[u8]) -> bool {
    let len = end - start;
    if len != expected.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len == expected.len(),
                start + len == end,
                end <= data.len(),
            ]);
            verus_builtin::decreases(len - i);
        });
        if data[start + i] != expected[i] {
            return false;
        }
        i = i + 1;
    }
    true
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= data.len(),
    ensures
        true,
))]
fn is_ed25519_key_type(data: &[u8], start: usize, end: usize) -> bool {
    if end - start != KEY_TYPE_LEN {
        return false;
    }
    data[start] == b's'
        && data[start + 1] == b's'
        && data[start + 2] == b'h'
        && data[start + 3] == b'-'
        && data[start + 4] == b'e'
        && data[start + 5] == b'd'
        && data[start + 6] == b'2'
        && data[start + 7] == b'5'
        && data[start + 8] == b'5'
        && data[start + 9] == b'1'
        && data[start + 10] == b'9'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= data.len(),
    ensures
        true,
))]
fn is_sha512(data: &[u8], start: usize, end: usize) -> bool {
    if end - start != HASH_LEN {
        return false;
    }
    data[start] == b's'
        && data[start + 1] == b'h'
        && data[start + 2] == b'a'
        && data[start + 3] == b'5'
        && data[start + 4] == b'1'
        && data[start + 5] == b'2'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap() < 64u8,
))]
fn b64_val(b: u8) -> Option<u8> {
    if b >= b'A' && b <= b'Z' {
        Some(b - b'A')
    } else if b >= b'a' && b <= b'z' {
        Some(b - b'a' + 26)
    } else if b >= b'0' && b <= b'9' {
        Some(b - b'0' + 52)
    } else if b == b'+' {
        Some(62)
    } else if b == b'/' {
        Some(63)
    } else {
        None
    }
}

/// Strict RFC 4648 base64 decode over `input[start..end]` ignoring `\r` and `\n`,
/// matching .NET `Convert.FromBase64String`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= input.len(),
    ensures
        final(out).len() == old(out).len(),
        r.is_some() ==> r.unwrap() <= old(out).len(),
))]
fn decode_base64_range(input: &[u8], start: usize, end: usize, out: &mut [u8]) -> Option<usize> {
    let mut q0: u8 = 0;
    let mut q1: u8 = 0;
    let mut q2: u8 = 0;
    let mut q: usize = 0;
    let mut w: usize = 0;
    let mut ended = false;
    let mut i: usize = start;

    while i < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= i && i <= end,
                end <= input.len(),
                q <= 3,
                out.len() == old(out).len(),
                w <= out.len(),
            ]);
            verus_builtin::decreases(end - i);
        });
        let b = input[i];
        i = i + 1;
        if b == b'\n' || b == b'\r' {
            continue;
        }
        if ended {
            return None;
        }
        if q == 0 {
            q0 = b;
            q = 1;
        } else if q == 1 {
            q1 = b;
            q = 2;
        } else if q == 2 {
            q2 = b;
            q = 3;
        } else {
            let q3 = b;
            q = 0;
            let a = match b64_val(q0) {
                Some(v) => v,
                None => return None,
            };
            let b1 = match b64_val(q1) {
                Some(v) => v,
                None => return None,
            };
            let pad2 = q2 == b'=';
            let pad3 = q3 == b'=';
            if pad2 && !pad3 {
                return None;
            }
            if pad2 {
                if (b1 & 0x0f) != 0 || out.len() - w < 1 {
                    return None;
                }
                out[w] = (a << 2) | (b1 >> 4);
                w = w + 1;
                ended = true;
            } else if pad3 {
                let c = match b64_val(q2) {
                    Some(v) => v,
                    None => return None,
                };
                if (c & 0x03) != 0 || out.len() - w < 2 {
                    return None;
                }
                out[w] = (a << 2) | (b1 >> 4);
                out[w + 1] = (b1 << 4) | (c >> 2);
                w = w + 2;
                ended = true;
            } else {
                let c = match b64_val(q2) {
                    Some(v) => v,
                    None => return None,
                };
                let d = match b64_val(q3) {
                    Some(v) => v,
                    None => return None,
                };
                if out.len() - w < 3 {
                    return None;
                }
                out[w] = (a << 2) | (b1 >> 4);
                out[w + 1] = (b1 << 4) | (c >> 2);
                out[w + 2] = (c << 6) | d;
                w = w + 3;
            }
        }
    }
    if q != 0 {
        return None;
    }
    Some(w)
}

/// Strict RFC 4648 base64 decode ignoring `\r` and `\n`, matching .NET `Convert.FromBase64String`.
/// Writes decoded bytes into `out` and returns the decoded length, or `None` on invalid input / overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        final(out).len() == old(out).len(),
        r.is_some() ==> r.unwrap() <= old(out).len(),
))]
pub fn decode_base64(input: &[u8], out: &mut [u8]) -> Option<usize> {
    decode_base64_range(input, 0, input.len(), out)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos + BEGIN_LEN <= h.len(),
    ensures
        true,
))]
fn matches_begin_armor(h: &[u8], pos: usize) -> bool {
    h[pos] == b'-' && h[pos + 1] == b'-' && h[pos + 2] == b'-' && h[pos + 3] == b'-' && h[pos + 4] == b'-'
        && h[pos + 5] == b'B' && h[pos + 6] == b'E' && h[pos + 7] == b'G' && h[pos + 8] == b'I' && h[pos + 9] == b'N'
        && h[pos + 10] == b' ' && h[pos + 11] == b'S' && h[pos + 12] == b'S' && h[pos + 13] == b'H' && h[pos + 14] == b' '
        && h[pos + 15] == b'S' && h[pos + 16] == b'I' && h[pos + 17] == b'G' && h[pos + 18] == b'N' && h[pos + 19] == b'A'
        && h[pos + 20] == b'T' && h[pos + 21] == b'U' && h[pos + 22] == b'R' && h[pos + 23] == b'E'
        && h[pos + 24] == b'-' && h[pos + 25] == b'-' && h[pos + 26] == b'-' && h[pos + 27] == b'-' && h[pos + 28] == b'-'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos + END_LEN <= h.len(),
    ensures
        true,
))]
fn matches_end_armor(h: &[u8], pos: usize) -> bool {
    h[pos] == b'-' && h[pos + 1] == b'-' && h[pos + 2] == b'-' && h[pos + 3] == b'-' && h[pos + 4] == b'-'
        && h[pos + 5] == b'E' && h[pos + 6] == b'N' && h[pos + 7] == b'D'
        && h[pos + 8] == b' ' && h[pos + 9] == b'S' && h[pos + 10] == b'S' && h[pos + 11] == b'H' && h[pos + 12] == b' '
        && h[pos + 13] == b'S' && h[pos + 14] == b'I' && h[pos + 15] == b'G' && h[pos + 16] == b'N' && h[pos + 17] == b'A'
        && h[pos + 18] == b'T' && h[pos + 19] == b'U' && h[pos + 20] == b'R' && h[pos + 21] == b'E'
        && h[pos + 22] == b'-' && h[pos + 23] == b'-' && h[pos + 24] == b'-' && h[pos + 25] == b'-' && h[pos + 26] == b'-'
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap() + BEGIN_LEN <= haystack.len(),
))]
fn find_begin_armor(haystack: &[u8]) -> Option<usize> {
    if BEGIN_LEN > haystack.len() {
        return None;
    }
    let last = haystack.len() - BEGIN_LEN;
    let mut i: usize = 0;
    while i <= last {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= last + 1,
                last + BEGIN_LEN == haystack.len(),
            ]);
            verus_builtin::decreases(last + 1 - i);
        });
        if matches_begin_armor(haystack, i) {
            return Some(i);
        }
        if i == last {
            break;
        }
        i = i + 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap() + END_LEN <= haystack.len(),
))]
fn find_end_armor(haystack: &[u8]) -> Option<usize> {
    if END_LEN > haystack.len() {
        return None;
    }
    let last = haystack.len() - END_LEN;
    let mut i: usize = 0;
    while i <= last {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= last + 1,
                last + END_LEN == haystack.len(),
            ]);
            verus_builtin::decreases(last + 1 - i);
        });
        if matches_end_armor(haystack, i) {
            return Some(i);
        }
        if i == last {
            break;
        }
        i = i + 1;
    }
    None
}

/// Extract base64-decoded payload between `-----BEGIN SSH SIGNATURE-----` and `-----END SSH SIGNATURE-----`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap() <= old(out).len(),
))]
pub fn unarmor(armored: &[u8], out: &mut [u8]) -> Option<usize> {
    let a = match find_begin_armor(armored) {
        Some(v) => v,
        None => return None,
    };
    let b = match find_end_armor(armored) {
        Some(v) => v,
        None => return None,
    };
    let start = a + BEGIN_LEN;
    if b < start {
        return None;
    }
    decode_base64_range(armored, start, b, out)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= data.len(),
    ensures
        true,
))]
fn parse_ed25519_key_range(data: &[u8], start: usize, end: usize) -> Option<[u8; 32]> {
    let mut r = new_cursor(start, end);
    let (ks, ke) = match r.bytes_span(data) {
        Some(v) => v,
        None => return None,
    };
    if !is_ed25519_key_type(data, ks, ke) {
        return None;
    }
    let (ps, pe) = match r.bytes_span(data) {
        Some(v) => v,
        None => return None,
    };
    if pe - ps != 32 || !r.is_done() {
        return None;
    }
    let mut out = [0u8; 32];
    let mut i: usize = 0;
    while i < 32 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 32,
                ps + 32 == pe,
                pe <= data.len(),
            ]);
            verus_builtin::decreases(32 - i);
        });
        out[i] = data[ps + i];
        i = i + 1;
    }
    Some(out)
}

/// Parse an OpenSSH `ssh-ed25519` public key wire blob (`"ssh-ed25519"` + 32-byte key).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn parse_ed25519_key_blob(blob: &[u8]) -> Option<[u8; 32]> {
    parse_ed25519_key_range(blob, 0, blob.len())
}

/// Base64-decode and validate an `ssh-ed25519` key blob for `ReleaseKeys.Parse`.
/// Returns the raw decoded blob length written to `blob_out` (for SHA-256 fingerprinting).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap() <= old(blob_out).len(),
))]
pub fn parse_ed25519_key_b64(b64: &[u8], blob_out: &mut [u8], pk_out: &mut [u8; 32]) -> Option<usize> {
    let n = match decode_base64(b64, blob_out) {
        Some(v) => v,
        None => return None,
    };
    let pk = match parse_ed25519_key_range(blob_out, 0, n) {
        Some(v) => v,
        None => return None,
    };
    *pk_out = pk;
    Some(n)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= src.len(),
    ensures
        r <= old(dst).len(),
        r <= end - start,
))]
fn copy_diag_range(src: &[u8], start: usize, end: usize, dst: &mut [u8]) -> usize {
    let len = end - start;
    let n = if len < dst.len() { len } else { dst.len() };
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n <= len,
                n <= dst.len(),
                start + len == end,
                end <= src.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        dst[i] = src[start + i];
        i = i + 1;
    }
    n
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        blob_len <= blob.len(),
    ensures
        r.is_ok() ==> r.unwrap().reserved_len <= old(reserved_out).len(),
        r.is_err() ==> r.unwrap_err().1 <= old(diag_out).len(),
))]
fn parse_sshsig_blob_len(
    blob: &[u8],
    blob_len: usize,
    expected_ns: &[u8],
    reserved_out: &mut [u8],
    diag_out: &mut [u8],
) -> Result<ParsedSshSig, (SshSigErr, usize)> {
    let mut r = new_cursor(0, blob_len);
    if !r.magic(blob) || r.u32_be(blob) != Some(1) {
        return Err((SshSigErr::NotV1Blob, 0));
    }
    let pub_span = match r.bytes_span(blob) {
        Some(v) => v,
        None => (0, 0),
    };
    let ns_span = r.bytes_span(blob);
    let reserved_span = r.bytes_span(blob);
    let hash_span = r.bytes_span(blob);
    let sig_span = match r.bytes_span(blob) {
        Some(v) => v,
        None => (0, 0),
    };

    let mut pub_r = new_cursor(pub_span.0, pub_span.1);
    let pub_kind = pub_r.bytes_span(blob);
    let pk_span = pub_r.bytes_span(blob);
    let pub_kind_ok = match pub_kind {
        Some((s, e)) => is_ed25519_key_type(blob, s, e),
        None => false,
    };
    if !pub_kind_ok {
        return Err((SshSigErr::NotEd25519Key, 0));
    }
    let (pk_s, pk_e) = match pk_span {
        Some(v) => v,
        None => return Err((SshSigErr::NotEd25519Key, 0)),
    };
    if pk_e - pk_s != 32 || !pub_r.is_done() {
        return Err((SshSigErr::NotEd25519Key, 0));
    }

    let ns_ok = match ns_span {
        Some((s, e)) => eq_span(blob, s, e, expected_ns),
        None => false,
    };
    if !ns_ok {
        let len = match ns_span {
            Some((s, e)) => copy_diag_range(blob, s, e, diag_out),
            None => 0,
        };
        return Err((SshSigErr::BadNamespace, len));
    }

    let hash_ok = match hash_span {
        Some((s, e)) => is_sha512(blob, s, e),
        None => false,
    };
    if !hash_ok {
        let len = match hash_span {
            Some((s, e)) => copy_diag_range(blob, s, e, diag_out),
            None => 0,
        };
        return Err((SshSigErr::BadHash, len));
    }

    let mut sig_r = new_cursor(sig_span.0, sig_span.1);
    let sig_kind = sig_r.bytes_span(blob);
    let sig_bytes = sig_r.bytes_span(blob);
    let sig_kind_ok = match sig_kind {
        Some((s, e)) => is_ed25519_key_type(blob, s, e),
        None => false,
    };
    if !sig_kind_ok {
        return Err((SshSigErr::MalformedSig, 0));
    }
    let (sig_s, sig_e) = match sig_bytes {
        Some(v) => v,
        None => return Err((SshSigErr::MalformedSig, 0)),
    };
    if sig_e - sig_s != 64 || !sig_r.is_done() || !r.is_done() {
        return Err((SshSigErr::MalformedSig, 0));
    }

    let (res_s, res_e) = match reserved_span {
        Some(v) => v,
        None => (0, 0),
    };
    let res_len = res_e - res_s;
    if res_len > reserved_out.len() {
        return Err((SshSigErr::BufferTooSmall, 0));
    }
    let mut k: usize = 0;
    while k < res_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= res_len,
                res_s + res_len == res_e,
                res_e <= blob.len(),
                res_len <= reserved_out.len(),
            ]);
            verus_builtin::decreases(res_len - k);
        });
        reserved_out[k] = blob[res_s + k];
        k = k + 1;
    }

    let mut pk_arr = [0u8; 32];
    let mut i: usize = 0;
    while i < 32 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 32,
                pk_s + 32 == pk_e,
                pk_e <= blob.len(),
            ]);
            verus_builtin::decreases(32 - i);
        });
        pk_arr[i] = blob[pk_s + i];
        i = i + 1;
    }

    let mut sig_arr = [0u8; 64];
    let mut j: usize = 0;
    while j < 64 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= 64,
                sig_s + 64 == sig_e,
                sig_e <= blob.len(),
            ]);
            verus_builtin::decreases(64 - j);
        });
        sig_arr[j] = blob[sig_s + j];
        j = j + 1;
    }

    Ok(ParsedSshSig {
        pubkey: pk_arr,
        sig: sig_arr,
        reserved_len: res_len,
    })
}

/// Parse a binary `SSHSIG` v1 blob.
///
/// On `BadNamespace` or `BadHash`, writes the offending field bytes into `diag_out` (truncated to
/// `diag_out.len()`) and returns its written length in the error tuple for exact caller diagnostics.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_ok() ==> r.unwrap().reserved_len <= old(reserved_out).len(),
        r.is_err() ==> r.unwrap_err().1 <= old(diag_out).len(),
))]
pub fn parse_sshsig_blob(
    blob: &[u8],
    expected_ns: &[u8],
    reserved_out: &mut [u8],
    diag_out: &mut [u8],
) -> Result<ParsedSshSig, (SshSigErr, usize)> {
    parse_sshsig_blob_len(blob, blob.len(), expected_ns, reserved_out, diag_out)
}

/// Unarmor and parse an armored OpenSSH `SSHSIG` v1 text block.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_ok() ==> r.unwrap().reserved_len <= old(reserved_out).len(),
        r.is_err() ==> r.unwrap_err().1 <= old(diag_out).len(),
))]
pub fn parse_sshsig_armored(
    armored: &[u8],
    expected_ns: &[u8],
    reserved_out: &mut [u8],
    diag_out: &mut [u8],
) -> Result<ParsedSshSig, (SshSigErr, usize)> {
    let mut blob = [0u8; MAX_BLOB_BYTES];
    let n = match unarmor(armored, &mut blob) {
        Some(v) => v,
        None => return Err((SshSigErr::NotArmor, 0)),
    };
    parse_sshsig_blob_len(&blob, n, expected_ns, reserved_out, diag_out)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        *old(pos) <= old(out).len(),
    ensures
        final(out).len() == old(out).len(),
        *final(pos) <= old(out).len(),
        r.is_some() ==> (data.len() <= u32::MAX as usize && *final(pos) == *old(pos) + 4 + data.len()),
        (data.len() <= u32::MAX as usize && *old(pos) + 4 + data.len() <= old(out).len()) ==> r.is_some(),
))]
fn put_wire(out: &mut [u8], pos: &mut usize, data: &[u8]) -> Option<()> {
    if data.len() > u32::MAX as usize {
        return None;
    }
    let p = *pos;
    if 4 > out.len() - p {
        return None;
    }
    let hdr_end = p + 4;
    if data.len() > out.len() - hdr_end {
        return None;
    }
    let len_u32 = data.len() as u32;
    out[p] = (len_u32 >> 24) as u8;
    out[p + 1] = ((len_u32 >> 16) & 0xFF) as u8;
    out[p + 2] = ((len_u32 >> 8) & 0xFF) as u8;
    out[p + 3] = (len_u32 & 0xFF) as u8;
    let mut i: usize = 0;
    while i < data.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= data.len(),
                out.len() == old(out).len(),
                hdr_end + data.len() <= out.len(),
            ]);
            verus_builtin::decreases(data.len() - i);
        });
        out[hdr_end + i] = data[i];
        i = i + 1;
    }
    *pos = hdr_end + data.len();
    Some(())
}

/// Frame the signed `SSHSIG` payload: `"SSHSIG" || put(ns) || put(reserved) || put("sha512") || put(sha512_digest)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            r.unwrap() <= old(out).len()
            && r.unwrap() as int == 6 + 4 + (namespace.len() as int) + 4 + (reserved.len() as int) + 4 + 6 + 4 + 64
        ),
        (namespace.len() <= u32::MAX as usize
            && reserved.len() <= u32::MAX as usize
            && 6 + 4 + (namespace.len() as int) + 4 + (reserved.len() as int) + 4 + 6 + 4 + 64 <= old(out).len() as int)
            ==> r.is_some(),
))]
pub fn frame_signed_payload(
    namespace: &[u8],
    reserved: &[u8],
    sha512_digest: &[u8; 64],
    out: &mut [u8],
) -> Option<usize> {
    if out.len() < MAGIC_LEN {
        return None;
    }
    out[0] = b'S';
    out[1] = b'S';
    out[2] = b'H';
    out[3] = b'S';
    out[4] = b'I';
    out[5] = b'G';
    let mut pos: usize = MAGIC_LEN;
    if put_wire(out, &mut pos, namespace).is_none() {
        return None;
    }
    if put_wire(out, &mut pos, reserved).is_none() {
        return None;
    }
    let hash_bytes: [u8; 6] = [b's', b'h', b'a', b'5', b'1', b'2'];
    if put_wire(out, &mut pos, &hash_bytes).is_none() {
        return None;
    }
    if put_wire(out, &mut pos, sha512_digest).is_none() {
        return None;
    }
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

        let bad_ns = synth_sshsig(b"other", b"sha512", &pk, &sig, &[]);
        let err = parse_sshsig_armored(&bad_ns, b"cx-update", &mut res, &mut diag).unwrap_err();
        assert_eq!(err.0, SshSigErr::BadNamespace);
        assert_eq!(&diag[..err.1], b"other");

        let trail = synth_sshsig(b"cx-update", b"sha512", &pk, &sig, &[0xFF]);
        assert_eq!(
            parse_sshsig_armored(&trail, b"cx-update", &mut res, &mut diag).unwrap_err().0,
            SshSigErr::MalformedSig
        );

        assert_eq!(parse_sshsig_armored(b"", b"cx-update", &mut res, &mut diag).unwrap_err().0, SshSigErr::NotArmor);
        assert_eq!(parse_sshsig_armored(BEGIN_ARMOR, b"cx-update", &mut res, &mut diag).unwrap_err().0, SshSigErr::NotArmor);
        let bad_len = [b'S', b'S', b'H', b'S', b'I', b'G', 0, 0, 0, 1, 0xFF, 0xFF, 0xFF, 0xFF];
        assert_eq!(parse_sshsig_blob(&bad_len, b"cx-update", &mut res, &mut diag).unwrap_err().0, SshSigErr::NotEd25519Key);

        let mut framed = [0u8; 128];
        let digest = [0xAAu8; 64];
        let flen = frame_signed_payload(b"cx-update", b"", &digest, &mut framed).expect("frame");
        assert_eq!(flen, 101);
        assert_eq!(&framed[..6], b"SSHSIG");
        assert_eq!(&framed[flen - 64..flen], &digest);
    }

    #[test]
    fn base64_rejects_noncanonical_padding_bits() {
        let mut out = [0u8; 8];
        // "AA==" is canonical (0x00), "AB==" has non-zero low 4 bits in 'B' (1).
        assert_eq!(decode_base64(b"AA==", &mut out), Some(1));
        assert_eq!(decode_base64(b"AB==", &mut out), None);
        // "AAA=" is canonical (0x00, 0x00), "AAB=" has non-zero low 2 bits in 'B' (1).
        assert_eq!(decode_base64(b"AAA=", &mut out), Some(2));
        assert_eq!(decode_base64(b"AAB=", &mut out), None);
    }

    #[test]
    fn oversized_reserved_returns_zero_diag_len() {
        let mut blob = Vec::new();
        let push_str = |dst: &mut Vec<u8>, s: &[u8]| {
            dst.extend_from_slice(&(s.len() as u32).to_be_bytes());
            dst.extend_from_slice(s);
        };
        let mut pk_blob = Vec::new();
        push_str(&mut pk_blob, b"ssh-ed25519");
        push_str(&mut pk_blob, &[0x11u8; 32]);
        let mut sig_blob = Vec::new();
        push_str(&mut sig_blob, b"ssh-ed25519");
        push_str(&mut sig_blob, &[0x22u8; 64]);

        blob.extend_from_slice(b"SSHSIG");
        blob.extend_from_slice(&1u32.to_be_bytes());
        push_str(&mut blob, &pk_blob);
        push_str(&mut blob, b"cx-update");
        push_str(&mut blob, &[0x41u8; 300]); // 300-byte reserved > 256-byte buffer
        push_str(&mut blob, b"sha512");
        push_str(&mut blob, &sig_blob);

        let mut res = [0u8; 256];
        let mut diag = [0u8; 128];
        let err = parse_sshsig_blob(&blob, b"cx-update", &mut res, &mut diag).unwrap_err();
        assert_eq!(err, (SshSigErr::BufferTooSmall, 0));
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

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

    #[kani::proof]
    #[kani::unwind(14)]
    fn proof_ed25519_key_blob_safe() {
        let raw: [u8; 56] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= raw.len());
        let _ = parse_ed25519_key_blob(&raw[..len]);
    }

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
