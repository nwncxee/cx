//! Verified UDP server ping endpoint parser and BNLM/BNLR packet codecs (`managed/Services/Perf/ServerPing.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PROBE_LEN: usize = 11;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        bytes@.len() == 0 || bytes@.len() > 64 ==> r == 0,
        r != 0 ==> ((r & 0xffff) >= 1 && (r >> 48) == 0),
))]
pub fn parse_endpoint(bytes: &[u8]) -> u64 {
    let len = bytes.len();
    if len == 0 || len > 64 {
        return 0;
    }

    let mut colon: usize = len;
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len == bytes@.len(),
                i <= len,
                len <= 64,
                colon <= len,
            ]);
            verus_builtin::decreases(len - i);
        });
        if bytes[i] == b':' {
            colon = i;
            break;
        }
        i += 1;
    }
    if colon >= len {
        return 0;
    }

    let mut ip_first = false;
    let mut d: usize = 0;
    while d < colon {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len == bytes@.len(),
                d <= colon,
                colon < len,
                len <= 64,
            ]);
            verus_builtin::decreases(colon - d);
        });
        if bytes[d] == b'.' {
            ip_first = true;
            break;
        }
        d += 1;
    }

    let (ip_at, ip_end, port_at, port_end) = if ip_first {
        (0usize, colon, colon + 1, len)
    } else {
        (colon + 1, len, 0usize, colon)
    };

    let mut ip: u32 = 0;
    let mut octets: u32 = 0;
    let mut val: i32 = -1;
    let mut p: usize = ip_at;
    while p <= ip_end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len == bytes@.len(),
                ip_at <= p,
                p <= ip_end + 1,
                ip_end <= len,
                len <= 64,
                val >= -1 && val <= 255,
                octets <= 4,
            ]);
            verus_builtin::decreases(ip_end + 1 - p);
        });
        if p == ip_end || bytes[p] == b'.' {
            if val < 0 || val > 255 || octets >= 4 {
                return 0;
            }
            ip = (ip << 8) | (val as u32);
            octets += 1;
            val = -1;
        } else if bytes[p] >= b'0' && bytes[p] <= b'9' {
            let cur = if val < 0 { 0i32 } else { val };
            let next = cur * 10 + ((bytes[p] - b'0') as i32);
            if next > 255 {
                return 0;
            }
            val = next;
        } else {
            return 0;
        }
        p += 1;
    }
    if octets != 4 {
        return 0;
    }

    let mut port: u32 = 0;
    let mut q: usize = port_at;
    while q < port_end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len == bytes@.len(),
                port_at <= q,
                q <= port_end,
                port_end <= len,
                len <= 64,
                port <= 65535,
            ]);
            verus_builtin::decreases(port_end - q);
        });
        let b = bytes[q];
        if b < b'0' || b > b'9' {
            return 0;
        }
        let next = port * 10 + ((b - b'0') as u32);
        if next > 65535 {
            return 0;
        }
        port = next;
        q += 1;
    }
    if port == 0 {
        return 0;
    }

    let packed = ((ip as u64) << 16) | (port as u64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(port >= 1 && port <= 65535);
        assert(((ip as u64) << 16) | (port as u64) != 0) by(bit_vector)
            requires port >= 1 && port <= 65535;
        assert((((((ip as u64) << 16) | (port as u64)) & 0xffffu64) == (port as u64))) by(bit_vector)
            requires port <= 65535;
        assert(((((ip as u64) << 16) | (port as u64)) >> 48) == 0u64) by(bit_vector)
            requires port <= 65535;
    }
    packed
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r[0] == b'B' && r[1] == b'N' && r[2] == b'L' && r[3] == b'M',
        r[4] == 0u8 && r[5] == 0u8,
        r[6] == (tag & 0xff) as u8,
        r[7] == (tag & 0xff) as u8,
        r[8] == ((tag >> 8) & 0xff) as u8,
        r[9] == ((tag >> 16) & 0xff) as u8,
        r[10] == ((tag >> 24) & 0xff) as u8,
))]
pub const fn build_probe(tag: u32) -> [u8; PROBE_LEN] {
    [
        b'B',
        b'N',
        b'L',
        b'M',
        0,
        0,
        (tag & 0xff) as u8,
        (tag & 0xff) as u8,
        ((tag >> 8) & 0xff) as u8,
        ((tag >> 16) & 0xff) as u8,
        ((tag >> 24) & 0xff) as u8,
    ]
}

#[cfg(verus_keep_ghost)]
verus! {

pub open spec fn spec_le_u32(b0: u8, b1: u8, b2: u8, b3: u8) -> u32 {
    (b0 as u32) | ((b1 as u32) << 8) | ((b2 as u32) << 16) | ((b3 as u32) << 24)
}

} // verus!

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (rx@.len() >= 11
            && rx@[0] == b'B'
            && rx@[1] == b'N'
            && rx@[2] == b'L'
            && rx@[3] == b'R'
            && spec_le_u32(rx@[7], rx@[8], rx@[9], rx@[10]) == tag),
))]
pub fn match_reply(rx: &[u8], tag: u32) -> bool {
    if rx.len() < PROBE_LEN {
        return false;
    }
    if rx[0] != b'B' || rx[1] != b'N' || rx[2] != b'L' || rx[3] != b'R' {
        return false;
    }
    let echoed = (rx[7] as u32)
        | ((rx[8] as u32) << 8)
        | ((rx[9] as u32) << 16)
        | ((rx[10] as u32) << 24);
    echoed == tag
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_endpoint_and_bnlm_codec_match_selfcheck() {
        let want: u64 = ((10u64 << 40) | (1u64 << 32) | (2u64 << 24) | (3u64 << 16)) | 5121;
        assert_eq!(parse_endpoint(b"10.1.2.3:5121"), want);
        assert_eq!(parse_endpoint(b"5121:10.1.2.3"), want);
        assert_eq!(parse_endpoint(b""), 0);
        assert_eq!(parse_endpoint(b"nope"), 0);
        assert_eq!(parse_endpoint(b"10.1.2:5121"), 0);
        assert_eq!(parse_endpoint(b"10.1.2.300:5121"), 0);
        assert_eq!(parse_endpoint(b"10.1.2.3:99999"), 0);
        assert_eq!(parse_endpoint(b"10.1.2.3:0"), 0);
        assert_eq!(parse_endpoint(b"10.1.2.3:"), 0);
        assert_eq!(parse_endpoint(b":5121"), 0);

        let tag = 0x1234_5678u32;
        let probe = build_probe(tag);
        assert_eq!(&probe[..4], b"BNLM");
        assert_eq!(probe[6], 0x78);
        let mut reply = probe;
        reply[3] = b'R';
        assert!(match_reply(&reply, tag));
        assert!(!match_reply(&reply, tag + 1));
        assert!(!match_reply(&probe, tag));
        assert!(!match_reply(&reply[..10], tag));
    }
}
