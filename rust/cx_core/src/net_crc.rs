//! Verus-verified NWN network CRC-32 slice-by-8 and packet/decompression header validation.
//!
//! Matches `CNetLayerInternal::CRCBuildTable`, `CNetLayerInternal::CRCBlock`,
//! `CNetLayerInternal::CRCVerifyFrame`, and `CNetLayerInternal::UncompressMessage` bit-for-bit:
//! reflected IEEE 802.3 polynomial `0xEDB8_8320`, initial state `0`, and no final bitwise invert.

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Reflected IEEE 802.3 CRC-32 polynomial used by `CNetLayerInternal::CRCBuildTable`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CRC_POLY: u32 = 0xEDB8_8320;

/// Number of entries in one CRC byte lookup slice (`256`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CRC_TABLE_ENTRIES: usize = 256;

/// Number of slices in the slice-by-8 table (`8`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CRC_SLICE_COUNT: usize = 8;

/// Total flat `u32` entries across all 8 slices (`8 * 256 = 2048`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CRC_SLICE8_LEN: usize = 2048;

/// Fixed NWN network frame header length (`CExoNet::FRAME_HEADER_LENGTH`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_HEADER_LEN: usize = 12;

/// Header length of a compressed NWN frame (`FRAME_HEADER_LEN + sizeof(u32)`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COMPRESSED_HEADER_LEN: usize = 16;

/// Frame signature byte `'M'` (`0x4D`) at offset 0 of every verified frame.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_MAGIC: u8 = 0x4D;

/// Packet flag bit at header offset 7 selecting persistent stream deflate (`z_inflate`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_STREAM_DEFLATE: u8 = 0x01;

/// Packet flag bit at header offset 7 selecting compressed payload framing.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLAG_COMPRESSED: u8 = 0x04;

/// Sentinel invalid player id (`CNetLayer::PLAYERID_INVALIDID`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLAYERID_INVALID: u32 = 0xFFFF_FFFE;

/// Engine uncompressed packet buffer cap (`20 MiB = 0x0140_0000`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_UNCOMPRESSED_PACKET: u32 = 0x0140_0000;

/// RFC 1951 deflate theoretical maximum output-to-input expansion ratio (`1032:1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_DEFLATE_EXPANSION: u64 = 1032;

/// Small-packet uncompressed byte grace ceiling (`64 KiB`) exempt from ratio checks.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SMALL_PACKET_GRACE: u32 = 65_536;

/// `FrameValidation::err` status codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_ERR_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_ERR_TOO_SHORT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_ERR_BAD_MAGIC: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_ERR_CRC_MISMATCH: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FRAME_ERR_TOO_LARGE: u8 = 4;

/// `UncompressValidation::err` status codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNCOMP_ERR_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNCOMP_ERR_INVALID_PLAYER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNCOMP_ERR_TOO_SHORT_HEADER: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNCOMP_ERR_TOO_SHORT_COMPRESSED: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNCOMP_ERR_EMPTY_COMPRESSED_PAYLOAD: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNCOMP_ERR_CLAIMED_TOO_LARGE: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNCOMP_ERR_RATIO_EXCEEDED: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UNCOMP_ERR_PREFIX_TRUNCATED: u8 = 7;

/// Result of validating a network frame header and CRC-16 digest.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FrameValidation {
    pub ok: u8,
    pub err: u8,
    pub expected_crc16: u16,
    pub actual_crc16: u16,
    pub _pad0: u16,
    pub payload_len: u32,
}

/// Result of validating an incoming packet header prior to decompression or dispatch.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct UncompressValidation {
    pub ok: u8,
    pub err: u8,
    pub compressed: u8,
    pub stream_deflate: u8,
    pub claimed_len: u32,
    pub payload_offset: u32,
    pub payload_len: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExFrameValidation(FrameValidation);

    #[verifier::external_type_specification]
    pub struct ExUncompressValidation(UncompressValidation);

    /// Single reflected CRC-32 bit iteration with polynomial `0xEDB8_8320`.
    pub open spec fn spec_crc_bit(v: u32) -> u32 {
        if (v & 1u32) != 0u32 {
            (v >> 1u32) ^ 0xEDB8_8320u32
        } else {
            v >> 1u32
        }
    }

    /// `rounds` iterations of `spec_crc_bit`.
    pub open spec fn spec_crc_bits(v: u32, rounds: nat) -> u32
        decreases rounds,
    {
        if rounds == 0 {
            v
        } else {
            spec_crc_bit(spec_crc_bits(v, (rounds - 1) as nat))
        }
    }

    /// Base 256-entry table `T[0][b]` produced by `CNetLayerInternal::CRCBuildTable`.
    pub open spec fn spec_crc_t0(b: u8) -> u32 {
        spec_crc_bits(b as u32, 8nat)
    }

    /// Exact 1-byte NWN `CRCBlock` transition step.
    pub open spec fn spec_crc_byte(crc: u32, b: u8) -> u32 {
        let idx = (((crc & 0xFFu32) ^ (b as u32)) as u8);
        (crc >> 8u32) ^ spec_crc_t0(idx)
    }

    /// Recurrence for the slice-by-8 lookup table `T[slice_idx][b]`.
    pub open spec fn spec_crc_table(slice_idx: nat, b: u8) -> u32
        decreases slice_idx,
    {
        if slice_idx == 0 {
            spec_crc_t0(b)
        } else {
            let prev = spec_crc_table((slice_idx - 1) as nat, b);
            (prev >> 8u32) ^ spec_crc_t0((prev & 0xFFu32) as u8)
        }
    }

    /// Well-formedness predicate for a flat 2048-entry slice-by-8 table (`8 * 256`).
    pub open spec fn spec_tables_wf(t: Seq<u32>) -> bool {
        t.len() == 2048
            && forall|idx: int| 0 <= idx < 2048
                ==> #[trigger] t[idx] == spec_crc_table((idx / 256) as nat, (idx % 256) as u8)
    }

    /// Specification of `CRCBlock` over `data[start .. start + len]` starting from `init`.
    pub open spec fn spec_crc_range(data: Seq<u8>, start: int, len: int, init: u32) -> u32
        decreases len,
    {
        if len <= 0 {
            init
        } else {
            spec_crc_byte(
                spec_crc_range(data, start, len - 1, init),
                data[start + len - 1],
            )
        }
    }

    /// Pure table-free bit-by-bit NWN `CRCBlock` over `data[start .. start + len]`.
    pub open spec fn spec_crc_bitwise_range(data: Seq<u8>, start: int, len: int, init: u32) -> u32
        decreases len,
    {
        if len <= 0 {
            init
        } else {
            spec_crc_bits(
                spec_crc_bitwise_range(data, start, len - 1, init) ^ (data[start + len - 1] as u32),
                8nat,
            )
        }
    }

    /// Full-buffer `CRCBlock` specification starting from NWN's initial seed `0`.
    pub open spec fn spec_crc_all(data: Seq<u8>) -> u32 {
        spec_crc_range(data, 0, data.len() as int, 0u32)
    }

    /// Big-endian 16-bit decode of two bytes.
    pub open spec fn spec_u16_be(b0: u8, b1: u8) -> u16 {
        (((b0 as u16) << 8u16) | (b1 as u16))
    }

    /// Little-endian 32-bit decode of four bytes.
    pub open spec fn spec_u32_le(b0: u8, b1: u8, b2: u8, b3: u8) -> u32 {
        (b0 as u32)
            | ((b1 as u32) << 8u32)
            | ((b2 as u32) << 16u32)
            | ((b3 as u32) << 24u32)
    }

    /// Complete validity predicate for `validate_uncompress_header`.
    pub open spec fn spec_uncompress_header_valid(
        player_id: u32,
        header_prefix: Seq<u8>,
        total_size: u32,
    ) -> bool {
        player_id != PLAYERID_INVALID
            && total_size >= 12u32
            && header_prefix.len() >= 12
            && (
                (header_prefix[7] & FLAG_COMPRESSED) == 0u8
                || (
                    total_size >= 17u32
                    && header_prefix.len() >= 16
                    && ({
                        let claimed = spec_u32_le(
                            header_prefix[12],
                            header_prefix[13],
                            header_prefix[14],
                            header_prefix[15],
                        );
                        let plen = (total_size - 16u32) as u64;
                        claimed <= MAX_UNCOMPRESSED_PACKET
                            && (
                                claimed <= SMALL_PACKET_GRACE
                                || (claimed as u64) <= plen * MAX_DEFLATE_EXPANSION + MAX_DEFLATE_EXPANSION
                            )
                    })
                )
            )
    }

    /// GF(2) linearity of one CRC bit step.
    pub proof fn lemma_crc_bit_xor(a: u32, b: u32)
        ensures
            spec_crc_bit(a ^ b) == (spec_crc_bit(a) ^ spec_crc_bit(b)),
    {
        let p: u32 = 0xEDB8_8320u32;
        let ab: u32 = a ^ b;
        assert(
            (if (ab & 1u32) != 0u32 { (ab >> 1u32) ^ p } else { ab >> 1u32 })
                == ((if (a & 1u32) != 0u32 { (a >> 1u32) ^ p } else { a >> 1u32 })
                    ^ (if (b & 1u32) != 0u32 { (b >> 1u32) ^ p } else { b >> 1u32 }))
        ) by (bit_vector)
            requires p == 0xEDB8_8320u32, ab == (a ^ b);
    }

    /// GF(2) linearity of `rounds` CRC bit steps.
    pub proof fn lemma_crc_bits_xor(a: u32, b: u32, rounds: nat)
        ensures
            spec_crc_bits(a ^ b, rounds) == (spec_crc_bits(a, rounds) ^ spec_crc_bits(b, rounds)),
        decreases rounds,
    {
        if rounds > 0 {
            lemma_crc_bits_xor(a, b, (rounds - 1) as nat);
            lemma_crc_bit_xor(
                spec_crc_bits(a, (rounds - 1) as nat),
                spec_crc_bits(b, (rounds - 1) as nat),
            );
        }
    }

    /// GF(2) linearity of the base lookup table `T[0]`.
    pub proof fn lemma_crc_t0_xor(a: u8, b: u8)
        ensures
            spec_crc_t0(a ^ b) == (spec_crc_t0(a) ^ spec_crc_t0(b)),
    {
        assert(((a ^ b) as u32) == ((a as u32) ^ (b as u32))) by (bit_vector);
        lemma_crc_bits_xor(a as u32, b as u32, 8nat);
    }

    /// GF(2) linearity of the 1-byte CRC step across both state and input byte.
    pub proof fn lemma_crc_byte_xor(c1: u32, c2: u32, b1: u8, b2: u8)
        ensures
            spec_crc_byte(c1 ^ c2, b1 ^ b2) == (spec_crc_byte(c1, b1) ^ spec_crc_byte(c2, b2)),
    {
        let i1: u8 = ((c1 & 0xFFu32) ^ (b1 as u32)) as u8;
        let i2: u8 = ((c2 & 0xFFu32) ^ (b2 as u32)) as u8;
        let i12: u8 = (((c1 ^ c2) & 0xFFu32) ^ ((b1 ^ b2) as u32)) as u8;
        assert(i12 == (i1 ^ i2)) by (bit_vector)
            requires
                i1 == (((c1 & 0xFFu32) ^ (b1 as u32)) as u8),
                i2 == (((c2 & 0xFFu32) ^ (b2 as u32)) as u8),
                i12 == ((((c1 ^ c2) & 0xFFu32) ^ ((b1 ^ b2) as u32)) as u8);
        lemma_crc_t0_xor(i1, i2);
        let t1: u32 = spec_crc_t0(i1);
        let t2: u32 = spec_crc_t0(i2);
        assert(
            (((c1 ^ c2) >> 8u32) ^ (t1 ^ t2))
                == (((c1 >> 8u32) ^ t1) ^ ((c2 >> 8u32) ^ t2))
        ) by (bit_vector);
    }

    /// Stepping a slice table entry with a zero byte advances to the next slice table.
    pub proof fn lemma_crc_table_step(k: nat, b: u8)
        ensures
            spec_crc_byte(spec_crc_table(k, b), 0u8) == spec_crc_table(k + 1, b),
    {
        let prev: u32 = spec_crc_table(k, b);
        assert((((prev & 0xFFu32) ^ (0u8 as u32)) as u8) == ((prev & 0xFFu32) as u8))
            by (bit_vector);
    }

    /// Stepping zero state with byte `b` yields `T[0][b]`.
    pub proof fn lemma_crc_byte_zero_init(b: u8)
        ensures
            spec_crc_byte(0u32, b) == spec_crc_table(0nat, b),
    {
        let idx: u8 = ((0u32 & 0xFFu32) ^ (b as u32)) as u8;
        assert(idx == b) by (bit_vector)
            requires idx == (((0u32 & 0xFFu32) ^ (b as u32)) as u8);
        let t: u32 = spec_crc_t0(b);
        assert(((0u32 >> 8u32) ^ t) == t) by (bit_vector);
    }

    /// Helper: feeding zero byte to an XOR of two values distributes over XOR.
    proof fn lemma_step_zero_xor2(a: u32, b: u32)
        ensures
            spec_crc_byte(a ^ b, 0u8) == (spec_crc_byte(a, 0u8) ^ spec_crc_byte(b, 0u8)),
    {
        assert((0u8 ^ 0u8) == 0u8) by (bit_vector);
        lemma_crc_byte_xor(a, b, 0u8, 0u8);
    }

    /// Helper: feeding byte `b` to `acc` equals `T[0][b] ^ step(acc, 0)`.
    proof fn lemma_step_split_byte(acc: u32, b: u8)
        ensures
            spec_crc_byte(acc, b) == (spec_crc_table(0nat, b) ^ spec_crc_byte(acc, 0u8)),
    {
        assert((0u32 ^ acc) == acc && (b ^ 0u8) == b) by (bit_vector);
        lemma_crc_byte_xor(0u32, acc, b, 0u8);
        lemma_crc_byte_zero_init(b);
    }

    /// Machine-checked algebraic equivalence between one slice-by-8 step and 8 sequential
    /// 1-byte CRC steps for arbitrary state `crc` and arbitrary bytes `b0..b7`.
    pub proof fn lemma_slice8_step_equiv(
        crc: u32,
        b0: u8,
        b1: u8,
        b2: u8,
        b3: u8,
        b4: u8,
        b5: u8,
        b6: u8,
        b7: u8,
    )
        ensures
            ({
                let c0 = ((crc & 0xFFu32) as u8) ^ b0;
                let c1 = (((crc >> 8u32) & 0xFFu32) as u8) ^ b1;
                let c2 = (((crc >> 16u32) & 0xFFu32) as u8) ^ b2;
                let c3 = (((crc >> 24u32) & 0xFFu32) as u8) ^ b3;
                let s1 = spec_crc_byte(crc, b0);
                let s2 = spec_crc_byte(s1, b1);
                let s3 = spec_crc_byte(s2, b2);
                let s4 = spec_crc_byte(s3, b3);
                let s5 = spec_crc_byte(s4, b4);
                let s6 = spec_crc_byte(s5, b5);
                let s7 = spec_crc_byte(s6, b6);
                let s8 = spec_crc_byte(s7, b7);
                s8 == (
                    spec_crc_table(7nat, c0)
                        ^ spec_crc_table(6nat, c1)
                        ^ spec_crc_table(5nat, c2)
                        ^ spec_crc_table(4nat, c3)
                        ^ spec_crc_table(3nat, b4)
                        ^ spec_crc_table(2nat, b5)
                        ^ spec_crc_table(1nat, b6)
                        ^ spec_crc_table(0nat, b7)
                )
            }),
    {
        let c0: u8 = ((crc & 0xFFu32) as u8) ^ b0;
        let c1: u8 = (((crc >> 8u32) & 0xFFu32) as u8) ^ b1;
        let c2: u8 = (((crc >> 16u32) & 0xFFu32) as u8) ^ b2;
        let c3: u8 = (((crc >> 24u32) & 0xFFu32) as u8) ^ b3;

        let sh1: u32 = crc >> 8u32;
        let sh2: u32 = crc >> 16u32;
        let sh3: u32 = crc >> 24u32;

        assert(
            (((crc & 0xFFu32) ^ (b0 as u32)) as u8) == c0
            && (((sh1 & 0xFFu32) ^ (b1 as u32)) as u8) == c1
            && (((sh2 & 0xFFu32) ^ (b2 as u32)) as u8) == c2
            && (((sh3 & 0xFFu32) ^ (b3 as u32)) as u8) == c3
            && (sh1 >> 8u32) == sh2
            && (sh2 >> 8u32) == sh3
            && (sh3 >> 8u32) == 0u32
            && (b1 ^ 0u8) == b1
            && (b2 ^ 0u8) == b2
            && (b3 ^ 0u8) == b3
        ) by (bit_vector)
            requires
                c0 == (((crc & 0xFFu32) as u8) ^ b0),
                c1 == ((((crc >> 8u32) & 0xFFu32) as u8) ^ b1),
                c2 == ((((crc >> 16u32) & 0xFFu32) as u8) ^ b2),
                c3 == ((((crc >> 24u32) & 0xFFu32) as u8) ^ b3),
                sh1 == (crc >> 8u32),
                sh2 == (crc >> 16u32),
                sh3 == (crc >> 24u32);

        // Step 1
        let s1 = spec_crc_byte(crc, b0);
        assert(s1 == (sh1 ^ spec_crc_table(0nat, c0)));

        // Step 2
        let s2 = spec_crc_byte(s1, b1);
        lemma_crc_byte_xor(sh1, spec_crc_table(0nat, c0), b1, 0u8);
        lemma_crc_table_step(0nat, c0);
        let a2 = spec_crc_table(0nat, c1) ^ spec_crc_table(1nat, c0);
        {
            let x = sh2;
            let y = spec_crc_table(0nat, c1);
            let z = spec_crc_table(1nat, c0);
            assert(((x ^ y) ^ z) == (x ^ (y ^ z))) by (bit_vector);
        }
        assert(s2 == (sh2 ^ a2));

        // Step 3
        let s3 = spec_crc_byte(s2, b2);
        lemma_crc_byte_xor(sh2, a2, b2, 0u8);
        lemma_step_zero_xor2(spec_crc_table(0nat, c1), spec_crc_table(1nat, c0));
        lemma_crc_table_step(0nat, c1);
        lemma_crc_table_step(1nat, c0);
        let a3 = spec_crc_table(0nat, c2) ^ (spec_crc_table(1nat, c1) ^ spec_crc_table(2nat, c0));
        {
            let x = sh3;
            let y = spec_crc_table(0nat, c2);
            let z = spec_crc_table(1nat, c1) ^ spec_crc_table(2nat, c0);
            assert(((x ^ y) ^ z) == (x ^ (y ^ z))) by (bit_vector);
        }
        assert(s3 == (sh3 ^ a3));

        // Step 4
        let s4 = spec_crc_byte(s3, b3);
        lemma_crc_byte_xor(sh3, a3, b3, 0u8);
        lemma_step_zero_xor2(
            spec_crc_table(0nat, c2),
            spec_crc_table(1nat, c1) ^ spec_crc_table(2nat, c0),
        );
        lemma_step_zero_xor2(spec_crc_table(1nat, c1), spec_crc_table(2nat, c0));
        lemma_crc_table_step(0nat, c2);
        lemma_crc_table_step(1nat, c1);
        lemma_crc_table_step(2nat, c0);
        {
            let t0c3 = spec_crc_table(0nat, c3);
            assert((0u32 ^ t0c3) == t0c3) by (bit_vector);
        }
        let p4_3 = spec_crc_table(3nat, c0);
        let p4_2 = spec_crc_table(2nat, c1);
        let p4_1 = spec_crc_table(1nat, c2);
        let p4_0 = spec_crc_table(0nat, c3);
        assert(s4 == (p4_0 ^ (p4_1 ^ (p4_2 ^ p4_3))));

        // Step 5
        let s5 = spec_crc_byte(s4, b4);
        lemma_step_split_byte(s4, b4);
        lemma_step_zero_xor2(p4_0, p4_1 ^ (p4_2 ^ p4_3));
        lemma_step_zero_xor2(p4_1, p4_2 ^ p4_3);
        lemma_step_zero_xor2(p4_2, p4_3);
        lemma_crc_table_step(0nat, c3);
        lemma_crc_table_step(1nat, c2);
        lemma_crc_table_step(2nat, c1);
        lemma_crc_table_step(3nat, c0);
        let p5_4 = spec_crc_table(4nat, c0);
        let p5_3 = spec_crc_table(3nat, c1);
        let p5_2 = spec_crc_table(2nat, c2);
        let p5_1 = spec_crc_table(1nat, c3);
        let p5_0 = spec_crc_table(0nat, b4);
        assert(s5 == (p5_0 ^ (p5_1 ^ (p5_2 ^ (p5_3 ^ p5_4)))));

        // Step 6
        let s6 = spec_crc_byte(s5, b5);
        lemma_step_split_byte(s5, b5);
        lemma_step_zero_xor2(p5_0, p5_1 ^ (p5_2 ^ (p5_3 ^ p5_4)));
        lemma_step_zero_xor2(p5_1, p5_2 ^ (p5_3 ^ p5_4));
        lemma_step_zero_xor2(p5_2, p5_3 ^ p5_4);
        lemma_step_zero_xor2(p5_3, p5_4);
        lemma_crc_table_step(0nat, b4);
        lemma_crc_table_step(1nat, c3);
        lemma_crc_table_step(2nat, c2);
        lemma_crc_table_step(3nat, c1);
        lemma_crc_table_step(4nat, c0);
        let p6_5 = spec_crc_table(5nat, c0);
        let p6_4 = spec_crc_table(4nat, c1);
        let p6_3 = spec_crc_table(3nat, c2);
        let p6_2 = spec_crc_table(2nat, c3);
        let p6_1 = spec_crc_table(1nat, b4);
        let p6_0 = spec_crc_table(0nat, b5);
        assert(s6 == (p6_0 ^ (p6_1 ^ (p6_2 ^ (p6_3 ^ (p6_4 ^ p6_5))))));

        // Step 7
        let s7 = spec_crc_byte(s6, b6);
        lemma_step_split_byte(s6, b6);
        lemma_step_zero_xor2(p6_0, p6_1 ^ (p6_2 ^ (p6_3 ^ (p6_4 ^ p6_5))));
        lemma_step_zero_xor2(p6_1, p6_2 ^ (p6_3 ^ (p6_4 ^ p6_5)));
        lemma_step_zero_xor2(p6_2, p6_3 ^ (p6_4 ^ p6_5));
        lemma_step_zero_xor2(p6_3, p6_4 ^ p6_5);
        lemma_step_zero_xor2(p6_4, p6_5);
        lemma_crc_table_step(0nat, b5);
        lemma_crc_table_step(1nat, b4);
        lemma_crc_table_step(2nat, c3);
        lemma_crc_table_step(3nat, c2);
        lemma_crc_table_step(4nat, c1);
        lemma_crc_table_step(5nat, c0);
        let p7_6 = spec_crc_table(6nat, c0);
        let p7_5 = spec_crc_table(5nat, c1);
        let p7_4 = spec_crc_table(4nat, c2);
        let p7_3 = spec_crc_table(3nat, c3);
        let p7_2 = spec_crc_table(2nat, b4);
        let p7_1 = spec_crc_table(1nat, b5);
        let p7_0 = spec_crc_table(0nat, b6);
        assert(s7 == (p7_0 ^ (p7_1 ^ (p7_2 ^ (p7_3 ^ (p7_4 ^ (p7_5 ^ p7_6)))))));

        // Step 8
        let s8 = spec_crc_byte(s7, b7);
        lemma_step_split_byte(s7, b7);
        lemma_step_zero_xor2(p7_0, p7_1 ^ (p7_2 ^ (p7_3 ^ (p7_4 ^ (p7_5 ^ p7_6)))));
        lemma_step_zero_xor2(p7_1, p7_2 ^ (p7_3 ^ (p7_4 ^ (p7_5 ^ p7_6))));
        lemma_step_zero_xor2(p7_2, p7_3 ^ (p7_4 ^ (p7_5 ^ p7_6)));
        lemma_step_zero_xor2(p7_3, p7_4 ^ (p7_5 ^ p7_6));
        lemma_step_zero_xor2(p7_4, p7_5 ^ p7_6);
        lemma_step_zero_xor2(p7_5, p7_6);
        lemma_crc_table_step(0nat, b6);
        lemma_crc_table_step(1nat, b5);
        lemma_crc_table_step(2nat, b4);
        lemma_crc_table_step(3nat, c3);
        lemma_crc_table_step(4nat, c2);
        lemma_crc_table_step(5nat, c1);
        lemma_crc_table_step(6nat, c0);

        let v0 = spec_crc_table(0nat, b7);
        let v1 = spec_crc_table(1nat, b6);
        let v2 = spec_crc_table(2nat, b5);
        let v3 = spec_crc_table(3nat, b4);
        let v4 = spec_crc_table(4nat, c3);
        let v5 = spec_crc_table(5nat, c2);
        let v6 = spec_crc_table(6nat, c1);
        let v7 = spec_crc_table(7nat, c0);
        assert(s8 == (v0 ^ (v1 ^ (v2 ^ (v3 ^ (v4 ^ (v5 ^ (v6 ^ v7))))))));
        assert(
            (v0 ^ (v1 ^ (v2 ^ (v3 ^ (v4 ^ (v5 ^ (v6 ^ v7)))))))
                == (((((((v7 ^ v6) ^ v5) ^ v4) ^ v3) ^ v2) ^ v1) ^ v0)
        ) by (bit_vector);
    }

    /// Unfold `spec_crc_range` by 8 bytes using one recursion step per assertion.
    proof fn lemma_crc_range_unfold8(data: Seq<u8>, start: int, k: int, init: u32)
        requires
            0 <= start,
            0 <= k,
            start + k + 8 <= data.len(),
        ensures
            ({
                let s0 = spec_crc_range(data, start, k, init);
                let s1 = spec_crc_byte(s0, data[start + k]);
                let s2 = spec_crc_byte(s1, data[start + k + 1]);
                let s3 = spec_crc_byte(s2, data[start + k + 2]);
                let s4 = spec_crc_byte(s3, data[start + k + 3]);
                let s5 = spec_crc_byte(s4, data[start + k + 4]);
                let s6 = spec_crc_byte(s5, data[start + k + 5]);
                let s7 = spec_crc_byte(s6, data[start + k + 6]);
                let s8 = spec_crc_byte(s7, data[start + k + 7]);
                spec_crc_range(data, start, k + 8, init) == s8
            }),
    {
        let r1 = spec_crc_range(data, start, k + 1, init);
        let r2 = spec_crc_range(data, start, k + 2, init);
        let r3 = spec_crc_range(data, start, k + 3, init);
        let r4 = spec_crc_range(data, start, k + 4, init);
        let r5 = spec_crc_range(data, start, k + 5, init);
        let r6 = spec_crc_range(data, start, k + 6, init);
        let r7 = spec_crc_range(data, start, k + 7, init);
        let r8 = spec_crc_range(data, start, k + 8, init);
        assert(r1 == spec_crc_byte(spec_crc_range(data, start, k, init), data[start + k]));
        assert(r2 == spec_crc_byte(r1, data[start + k + 1]));
        assert(r3 == spec_crc_byte(r2, data[start + k + 2]));
        assert(r4 == spec_crc_byte(r3, data[start + k + 3]));
        assert(r5 == spec_crc_byte(r4, data[start + k + 4]));
        assert(r6 == spec_crc_byte(r5, data[start + k + 5]));
        assert(r7 == spec_crc_byte(r6, data[start + k + 6]));
        assert(r8 == spec_crc_byte(r7, data[start + k + 7]));
    }

    /// Helper: when the low 8 bits of `hi` are zero, 8 CRC bit steps reduce to `hi >> 8`.
    proof fn lemma_crc_bits_high_bytes(hi: u32)
        requires
            (hi & 0xFFu32) == 0u32,
        ensures
            spec_crc_bits(hi, 8nat) == (hi >> 8u32),
    {
        assert(
            (hi & 1u32) == 0u32
            && ((hi >> 1u32) & 1u32) == 0u32
            && ((hi >> 2u32) & 1u32) == 0u32
            && ((hi >> 3u32) & 1u32) == 0u32
            && ((hi >> 4u32) & 1u32) == 0u32
            && ((hi >> 5u32) & 1u32) == 0u32
            && ((hi >> 6u32) & 1u32) == 0u32
            && ((hi >> 7u32) & 1u32) == 0u32
            && ((hi >> 1u32) >> 1u32) == (hi >> 2u32)
            && ((hi >> 2u32) >> 1u32) == (hi >> 3u32)
            && ((hi >> 3u32) >> 1u32) == (hi >> 4u32)
            && ((hi >> 4u32) >> 1u32) == (hi >> 5u32)
            && ((hi >> 5u32) >> 1u32) == (hi >> 6u32)
            && ((hi >> 6u32) >> 1u32) == (hi >> 7u32)
            && ((hi >> 7u32) >> 1u32) == (hi >> 8u32)
        ) by (bit_vector)
            requires (hi & 0xFFu32) == 0u32;

        let b0 = spec_crc_bits(hi, 0nat);
        assert(b0 == hi);
        let b1 = spec_crc_bits(hi, 1nat);
        assert(b1 == spec_crc_bit(b0));
        assert(b1 == (hi >> 1u32));
        let b2 = spec_crc_bits(hi, 2nat);
        assert(b2 == spec_crc_bit(b1));
        assert(b2 == (hi >> 2u32));
        let b3 = spec_crc_bits(hi, 3nat);
        assert(b3 == spec_crc_bit(b2));
        assert(b3 == (hi >> 3u32));
        let b4 = spec_crc_bits(hi, 4nat);
        assert(b4 == spec_crc_bit(b3));
        assert(b4 == (hi >> 4u32));
        let b5 = spec_crc_bits(hi, 5nat);
        assert(b5 == spec_crc_bit(b4));
        assert(b5 == (hi >> 5u32));
        let b6 = spec_crc_bits(hi, 6nat);
        assert(b6 == spec_crc_bit(b5));
        assert(b6 == (hi >> 6u32));
        let b7 = spec_crc_bits(hi, 7nat);
        assert(b7 == spec_crc_bit(b6));
        assert(b7 == (hi >> 7u32));
        let b8 = spec_crc_bits(hi, 8nat);
        assert(b8 == spec_crc_bit(b7));
        assert(b8 == (hi >> 8u32));
    }

    /// End-to-end equivalence between one table-driven byte step `spec_crc_byte` and
    /// 8 raw table-free reflected polynomial bit iterations `spec_crc_bits(crc ^ b, 8)`.
    pub proof fn lemma_crc_byte_eq_bitwise(crc: u32, b: u8)
        ensures
            spec_crc_byte(crc, b) == spec_crc_bits(crc ^ (b as u32), 8nat),
    {
        let hi: u32 = crc & 0xFFFF_FF00u32;
        let lo: u32 = (crc & 0xFFu32) ^ (b as u32);
        let idx: u8 = lo as u8;
        assert(
            (hi & 0xFFu32) == 0u32
            && (hi >> 8u32) == (crc >> 8u32)
            && (crc ^ (b as u32)) == (hi ^ lo)
            && (idx as u32) == lo
        ) by (bit_vector)
            requires
                hi == (crc & 0xFFFF_FF00u32),
                lo == ((crc & 0xFFu32) ^ (b as u32)),
                idx == (lo as u8);
        lemma_crc_bits_xor(hi, lo, 8nat);
        lemma_crc_bits_high_bytes(hi);
        assert(spec_crc_bits(lo, 8nat) == spec_crc_t0(idx));
        assert(spec_crc_byte(crc, b) == ((crc >> 8u32) ^ spec_crc_t0(idx)));
    }

    /// End-to-end equivalence between `spec_crc_range` (hence `crc_slice8`) and pure
    /// table-free bit-by-bit CRC-32 across arbitrary ranges and initial seeds.
    pub proof fn lemma_crc_range_eq_bitwise(data: Seq<u8>, start: int, len: int, init: u32)
        requires
            0 <= start,
            0 <= len,
            start + len <= data.len(),
        ensures
            spec_crc_range(data, start, len, init) == spec_crc_bitwise_range(data, start, len, init),
        decreases len,
    {
        if len > 0 {
            lemma_crc_range_eq_bitwise(data, start, len - 1, init);
            lemma_crc_byte_eq_bitwise(
                spec_crc_range(data, start, len - 1, init),
                data[start + len - 1],
            );
        }
    }

    /// Streaming chunk concatenation identity for `spec_crc_range`.
    pub proof fn lemma_crc_range_concat(data: Seq<u8>, s: int, a: int, b: int, init: u32)
        requires
            0 <= s,
            0 <= a,
            0 <= b,
            s + a + b <= data.len(),
        ensures
            spec_crc_range(data, s, a + b, init)
                == spec_crc_range(data, s + a, b, spec_crc_range(data, s, a, init)),
        decreases b,
    {
        if b > 0 {
            lemma_crc_range_concat(data, s, a, b - 1, init);
            assert(a + b - 1 == a + (b - 1));
            assert(s + (a + b) - 1 == (s + a) + b - 1);
        }
    }
}

/// Compile-time generator for the static 8x256 slice-by-8 CRC table.
#[cfg_attr(verus_keep_ghost, verifier::external)]
const fn build_crc_tables_const() -> [u32; CRC_SLICE8_LEN] {
    let mut t = [0u32; CRC_SLICE8_LEN];
    let mut i = 0usize;
    while i < CRC_TABLE_ENTRIES {
        let mut c = i as u32;
        let mut bit = 0u32;
        while bit < 8 {
            if (c & 1) != 0 {
                c = (c >> 1) ^ CRC_POLY;
            } else {
                c >>= 1;
            }
            bit += 1;
        }
        t[i] = c;
        i += 1;
    }
    let mut slice = 1usize;
    while slice < CRC_SLICE_COUNT {
        let mut j = 0usize;
        while j < CRC_TABLE_ENTRIES {
            let prev = t[(slice - 1) * CRC_TABLE_ENTRIES + j];
            t[slice * CRC_TABLE_ENTRIES + j] = (prev >> 8) ^ t[(prev & 0xFF) as usize];
            j += 1;
        }
        slice += 1;
    }
    t
}

/// Precomputed flat `8 * 256` slice-by-8 CRC-32 lookup table (`T[slice * 256 + byte]`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub static CRC_TABLES: [u32; CRC_SLICE8_LEN] = build_crc_tables_const();

/// Borrow the precomputed slice-by-8 table with verified well-formedness postcondition.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_tables_wf(r@),
))]
pub fn crc_tables() -> &'static [u32] {
    &CRC_TABLES
}

/// Fill `out` (`len == 2048`) with the verified 8x256 slice-by-8 CRC-32 lookup table.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(out).len() == CRC_SLICE8_LEN,
    ensures
        spec_tables_wf(final(out)@),
))]
pub fn fill_crc_tables(out: &mut [u32]) {
    let mut i: usize = 0;
    while i < CRC_TABLE_ENTRIES {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 256,
                out.len() == CRC_SLICE8_LEN,
                forall|idx: int| 0 <= idx < i as int
                    ==> #[trigger] out@[idx] == spec_crc_table(0nat, idx as u8),
            ]);
            verus_builtin::decreases(256 - i);
        });
        let iu: u32 = i as u32;
        let mut c: u32 = iu;
        let mut bit: usize = 0;
        while bit < 8 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    bit <= 8,
                    i < 256,
                    iu == i as u32,
                    c == spec_crc_bits(iu, bit as nat),
                ]);
                verus_builtin::decreases(8 - bit);
            });
            if (c & 1u32) != 0u32 {
                c = (c >> 1u32) ^ CRC_POLY;
            } else {
                c = c >> 1u32;
            }
            bit = bit + 1;
        }
        out[i] = c;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((iu as u8 as u32) == iu) by (bit_vector)
                requires iu < 256u32;
            assert((i as u8) == (iu as u8));
            assert(out@[i as int] == spec_crc_table(0nat, i as u8));
        }
        i = i + 1;
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|idx: int| 0 <= idx < 256
            implies #[trigger] out@[idx] == spec_crc_table((idx / 256) as nat, (idx % 256) as u8)
        by {
            assert(idx / 256 == 0 && idx % 256 == idx);
        }
    }

    let mut slice: usize = 1;
    while slice < CRC_SLICE_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= slice && slice <= 8,
                out.len() == CRC_SLICE8_LEN,
                forall|idx: int| 0 <= idx < (slice as int) * 256
                    ==> #[trigger] out@[idx] == spec_crc_table((idx / 256) as nat, (idx % 256) as u8),
            ]);
            verus_builtin::decreases(8 - slice);
        });
        let mut j: usize = 0;
        while j < CRC_TABLE_ENTRIES {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= slice && slice < 8,
                    j <= 256,
                    out.len() == CRC_SLICE8_LEN,
                    forall|idx: int| 0 <= idx < (slice as int) * 256 + (j as int)
                        ==> #[trigger] out@[idx] == spec_crc_table((idx / 256) as nat, (idx % 256) as u8),
                ]);
                verus_builtin::decreases(256 - j);
            });
            let prev_idx = (slice - 1) * CRC_TABLE_ENTRIES + j;
            let prev = out[prev_idx];
            let lo_u32 = prev & 0xFFu32;
            let lo_idx = lo_u32 as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(lo_u32 < 256u32 && (lo_u32 as u8) == ((prev & 0xFFu32) as u8))
                    by (bit_vector)
                    requires lo_u32 == (prev & 0xFFu32);
                assert(((prev_idx as int) / 256) == (slice as int) - 1);
                assert(((prev_idx as int) % 256) == (j as int));
                assert(prev == spec_crc_table((slice - 1) as nat, j as u8));
                assert(((lo_idx as int) / 256) == 0);
                assert(((lo_idx as int) % 256) == (lo_idx as int));
                assert(out@[lo_idx as int] == spec_crc_t0((prev & 0xFFu32) as u8));
            }
            let next_val = (prev >> 8u32) ^ out[lo_idx];
            let dst_idx = slice * CRC_TABLE_ENTRIES + j;
            out[dst_idx] = next_val;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(((dst_idx as int) / 256) == (slice as int));
                assert(((dst_idx as int) % 256) == (j as int));
                assert(out@[dst_idx as int] == spec_crc_table(slice as nat, j as u8));
            }
            j = j + 1;
        }
        slice = slice + 1;
    }
}

/// Build a freshly verified `Vec<u32>` containing all 2048 slice-by-8 CRC table entries.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_tables_wf(r@),
))]
pub fn build_crc_tables_vec() -> Vec<u32> {
    let mut t: Vec<u32> = vec![0u32; CRC_SLICE8_LEN];
    fill_crc_tables(t.as_mut_slice());
    t
}

/// Verify that a 256-entry engine CRC table matches `CNetLayerInternal`'s polynomial table.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (
            engine_t0.len() == 256
            && forall|i: int| 0 <= i < 256 ==> #[trigger] engine_t0@[i] == spec_crc_t0(i as u8)
        ),
))]
pub fn verify_crc_table(engine_t0: &[u32]) -> bool {
    if engine_t0.len() != CRC_TABLE_ENTRIES {
        return false;
    }
    let tables = crc_tables();
    let mut i: usize = 0;
    while i < CRC_TABLE_ENTRIES {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 256,
                engine_t0.len() == 256,
                spec_tables_wf(tables@),
                forall|j: int| 0 <= j < i as int ==> #[trigger] engine_t0@[j] == spec_crc_t0(j as u8),
            ]);
            verus_builtin::decreases(256 - i);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(((i as int) / 256) == 0);
            assert(((i as int) % 256) == (i as int));
            assert(tables@[i as int] == spec_crc_t0(i as u8));
        }
        if engine_t0[i] != tables[i] {
            return false;
        }
        i = i + 1;
    }
    true
}

/// Single-byte CRC step using verified lookup table `T[0]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_tables_wf(tables@),
    ensures
        r == spec_crc_byte(crc, byte),
))]
fn crc_step_with_table(crc: u32, byte: u8, tables: &[u32]) -> u32 {
    let idx_u32 = (crc & 0xFFu32) ^ (byte as u32);
    let idx = idx_u32 as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(idx_u32 < 256u32 && (idx_u32 as u8) == (((crc & 0xFFu32) ^ (byte as u32)) as u8))
            by (bit_vector)
            requires idx_u32 == ((crc & 0xFFu32) ^ (byte as u32));
        assert(((idx as int) / 256) == 0);
        assert(((idx as int) % 256) == (idx as int));
        assert(tables@[idx as int] == spec_crc_t0(idx_u32 as u8));
    }
    (crc >> 8u32) ^ tables[idx]
}

/// Single-byte NWN `CRCBlock` transition step.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_crc_byte(crc, byte),
))]
pub fn crc_step(crc: u32, byte: u8) -> u32 {
    crc_step_with_table(crc, byte, crc_tables())
}

/// Reference 1-byte-at-a-time NWN CRC over `data[start..end]` starting from `init`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= data.len(),
    ensures
        r == spec_crc_range(data@, start as int, (end - start) as int, init),
))]
pub fn crc_reference_range(data: &[u8], start: usize, end: usize, init: u32) -> u32 {
    let tables = crc_tables();
    let mut crc = init;
    let mut pos = start;
    while pos < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= pos && pos <= end,
                end <= data.len(),
                spec_tables_wf(tables@),
                crc == spec_crc_range(data@, start as int, (pos - start) as int, init),
            ]);
            verus_builtin::decreases(end - pos);
        });
        crc = crc_step_with_table(crc, data[pos], tables);
        pos = pos + 1;
    }
    crc
}

/// Reference 1-byte-at-a-time NWN `CRCBlock` over `data` (seed `0`, no final invert).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_crc_all(data@),
))]
pub fn crc_reference(data: &[u8]) -> u32 {
    crc_reference_range(data, 0, data.len(), 0u32)
}

/// Slice-by-8 NWN CRC over `data[start..end]` starting from `init`, verified equivalent
/// to `crc_reference_range` on every input and length.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= data.len(),
        spec_tables_wf(tables@),
    ensures
        r == spec_crc_range(data@, start as int, (end - start) as int, init),
))]
pub fn crc_slice8_with_table(
    data: &[u8],
    start: usize,
    end: usize,
    init: u32,
    tables: &[u32],
) -> u32 {
    let mut crc = init;
    let mut pos = start;
    while end - pos >= 8 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= pos && pos <= end,
                end <= data.len(),
                spec_tables_wf(tables@),
                crc == spec_crc_range(data@, start as int, (pos - start) as int, init),
            ]);
            verus_builtin::decreases(end - pos);
        });

        let b0 = data[pos];
        let b1 = data[pos + 1];
        let b2 = data[pos + 2];
        let b3 = data[pos + 3];
        let b4 = data[pos + 4];
        let b5 = data[pos + 5];
        let b6 = data[pos + 6];
        let b7 = data[pos + 7];

        let lo = (b0 as u32)
            | ((b1 as u32) << 8u32)
            | ((b2 as u32) << 16u32)
            | ((b3 as u32) << 24u32);
        let w0 = crc ^ lo;
        let u0 = w0 & 0xFFu32;
        let u1 = (w0 >> 8u32) & 0xFFu32;
        let u2 = (w0 >> 16u32) & 0xFFu32;
        let u3 = (w0 >> 24u32) & 0xFFu32;

        #[cfg(verus_keep_ghost)]
        proof! {
            assert(
                u0 < 256u32
                && u1 < 256u32
                && u2 < 256u32
                && u3 < 256u32
                && (u0 as u8) == (((crc & 0xFFu32) as u8) ^ b0)
                && (u1 as u8) == ((((crc >> 8u32) & 0xFFu32) as u8) ^ b1)
                && (u2 as u8) == ((((crc >> 16u32) & 0xFFu32) as u8) ^ b2)
                && (u3 as u8) == ((((crc >> 24u32) & 0xFFu32) as u8) ^ b3)
            ) by (bit_vector)
                requires
                    lo == ((b0 as u32) | ((b1 as u32) << 8u32) | ((b2 as u32) << 16u32) | ((b3 as u32) << 24u32)),
                    w0 == (crc ^ lo),
                    u0 == (w0 & 0xFFu32),
                    u1 == ((w0 >> 8u32) & 0xFFu32),
                    u2 == ((w0 >> 16u32) & 0xFFu32),
                    u3 == ((w0 >> 24u32) & 0xFFu32);
        }

        let i7 = 1792usize + (u0 as usize);
        let i6 = 1536usize + (u1 as usize);
        let i5 = 1280usize + (u2 as usize);
        let i4 = 1024usize + (u3 as usize);
        let i3 = 768usize + (b4 as usize);
        let i2 = 512usize + (b5 as usize);
        let i1 = 256usize + (b6 as usize);
        let i0 = b7 as usize;

        #[cfg(verus_keep_ghost)]
        proof! {
            assert(((i7 as int) / 256) == 7 && ((i7 as int) % 256) == (u0 as int));
            assert(((i6 as int) / 256) == 6 && ((i6 as int) % 256) == (u1 as int));
            assert(((i5 as int) / 256) == 5 && ((i5 as int) % 256) == (u2 as int));
            assert(((i4 as int) / 256) == 4 && ((i4 as int) % 256) == (u3 as int));
            assert(((i3 as int) / 256) == 3 && ((i3 as int) % 256) == (b4 as int));
            assert(((i2 as int) / 256) == 2 && ((i2 as int) % 256) == (b5 as int));
            assert(((i1 as int) / 256) == 1 && ((i1 as int) % 256) == (b6 as int));
            assert(((i0 as int) / 256) == 0 && ((i0 as int) % 256) == (b7 as int));
            assert(tables@[i7 as int] == spec_crc_table(7nat, ((crc & 0xFFu32) as u8) ^ b0));
            assert(tables@[i6 as int] == spec_crc_table(6nat, (((crc >> 8u32) & 0xFFu32) as u8) ^ b1));
            assert(tables@[i5 as int] == spec_crc_table(5nat, (((crc >> 16u32) & 0xFFu32) as u8) ^ b2));
            assert(tables@[i4 as int] == spec_crc_table(4nat, (((crc >> 24u32) & 0xFFu32) as u8) ^ b3));
            assert(tables@[i3 as int] == spec_crc_table(3nat, b4));
            assert(tables@[i2 as int] == spec_crc_table(2nat, b5));
            assert(tables@[i1 as int] == spec_crc_table(1nat, b6));
            assert(tables@[i0 as int] == spec_crc_table(0nat, b7));
            lemma_slice8_step_equiv(crc, b0, b1, b2, b3, b4, b5, b6, b7);
            lemma_crc_range_unfold8(data@, start as int, (pos - start) as int, init);
        }

        crc = tables[i7]
            ^ tables[i6]
            ^ tables[i5]
            ^ tables[i4]
            ^ tables[i3]
            ^ tables[i2]
            ^ tables[i1]
            ^ tables[i0];
        pos = pos + 8;
    }

    while pos < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= pos && pos <= end,
                end <= data.len(),
                spec_tables_wf(tables@),
                crc == spec_crc_range(data@, start as int, (pos - start) as int, init),
            ]);
            verus_builtin::decreases(end - pos);
        });
        crc = crc_step_with_table(crc, data[pos], tables);
        pos = pos + 1;
    }
    crc
}

/// Slice-by-8 NWN CRC over `data[start..end]` starting from `init`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end && end <= data.len(),
    ensures
        r == spec_crc_range(data@, start as int, (end - start) as int, init),
))]
pub fn crc_slice8_range(data: &[u8], start: usize, end: usize, init: u32) -> u32 {
    crc_slice8_with_table(data, start, end, init, crc_tables())
}

/// Slice-by-8 NWN `CRCBlock` over `data` (seed `0`, no final invert), verified bit-for-bit
/// equivalent to `crc_reference(data)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_crc_all(data@),
))]
pub fn crc_slice8(data: &[u8]) -> u32 {
    crc_slice8_with_table(data, 0, data.len(), 0u32, crc_tables())
}

/// Validate an NWN network frame (`CNetLayerInternal::CRCVerifyFrame` semantics):
/// requires `frame.len() >= 12`, magic `'M'` at offset 0, and big-endian CRC-16 at `[1..3]`
/// matching the low 16 bits of `crc_slice8` over `frame[3..]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 0u8 || r.ok == 1u8,
        (r.ok == 1u8) <==> (
            frame@.len() >= FRAME_HEADER_LEN as int
            && frame@[0] == FRAME_MAGIC
            && frame@.len() - (FRAME_HEADER_LEN as int) <= u32::MAX as int
            && spec_u16_be(frame@[1], frame@[2])
                == (spec_crc_range(frame@, 3, frame@.len() - 3, 0u32) as u16)
        ),
        r.ok == 1u8 ==> (
            r.err == FRAME_ERR_OK
            && frame.len() >= FRAME_HEADER_LEN
            && frame@[0] == FRAME_MAGIC
            && r.expected_crc16 == spec_u16_be(frame@[1], frame@[2])
            && r.actual_crc16 == (spec_crc_range(frame@, 3, (frame@.len() - 3) as int, 0u32) as u16)
            && r.expected_crc16 == r.actual_crc16
            && (r.payload_len as int) == frame@.len() - (FRAME_HEADER_LEN as int)
        ),
        (r.err == FRAME_ERR_OK) <==> (r.ok == 1u8),
        (r.err == FRAME_ERR_TOO_SHORT) <==> (frame@.len() < FRAME_HEADER_LEN as int),
        (r.err == FRAME_ERR_BAD_MAGIC) <==> (
            frame@.len() >= FRAME_HEADER_LEN as int && frame@[0] != FRAME_MAGIC
        ),
        (r.err == FRAME_ERR_TOO_LARGE) <==> (
            frame@.len() >= FRAME_HEADER_LEN as int
            && frame@[0] == FRAME_MAGIC
            && frame@.len() - (FRAME_HEADER_LEN as int) > u32::MAX as int
        ),
        (r.err == FRAME_ERR_CRC_MISMATCH) <==> (
            frame@.len() >= FRAME_HEADER_LEN as int
            && frame@[0] == FRAME_MAGIC
            && frame@.len() - (FRAME_HEADER_LEN as int) <= u32::MAX as int
            && spec_u16_be(frame@[1], frame@[2])
                != (spec_crc_range(frame@, 3, frame@.len() - 3, 0u32) as u16)
        ),
        r.err == FRAME_ERR_CRC_MISMATCH ==> (
            r.ok == 0u8
            && r.expected_crc16 == spec_u16_be(frame@[1], frame@[2])
            && r.actual_crc16 == (spec_crc_range(frame@, 3, frame@.len() - 3, 0u32) as u16)
        ),
))]
pub fn validate_net_frame(frame: &[u8]) -> FrameValidation {
    if frame.len() < FRAME_HEADER_LEN {
        return FrameValidation {
            ok: 0,
            err: FRAME_ERR_TOO_SHORT,
            expected_crc16: 0,
            actual_crc16: 0,
            _pad0: 0,
            payload_len: 0,
        };
    }
    if frame[0] != FRAME_MAGIC {
        return FrameValidation {
            ok: 0,
            err: FRAME_ERR_BAD_MAGIC,
            expected_crc16: 0,
            actual_crc16: 0,
            _pad0: 0,
            payload_len: 0,
        };
    }
    let payload_usize = frame.len() - FRAME_HEADER_LEN;
    if payload_usize > (u32::MAX as usize) {
        return FrameValidation {
            ok: 0,
            err: FRAME_ERR_TOO_LARGE,
            expected_crc16: 0,
            actual_crc16: 0,
            _pad0: 0,
            payload_len: 0,
        };
    }
    let expected = ((frame[1] as u16) << 8u16) | (frame[2] as u16);
    let actual = crc_slice8_range(frame, 3, frame.len(), 0u32) as u16;
    if expected != actual {
        return FrameValidation {
            ok: 0,
            err: FRAME_ERR_CRC_MISMATCH,
            expected_crc16: expected,
            actual_crc16: actual,
            _pad0: 0,
            payload_len: 0,
        };
    }
    FrameValidation {
        ok: 1,
        err: FRAME_ERR_OK,
        expected_crc16: expected,
        actual_crc16: actual,
        _pad0: 0,
        payload_len: payload_usize as u32,
    }
}

/// Pre-validate an incoming packet header before `CNetLayerInternal::UncompressMessage` runs.
///
/// `header_prefix` needs only the readable leading bytes of the packet (up to 16 bytes), while
/// `total_size` is the packet byte length reported by the caller. Rejects invalid player IDs,
/// header/compressed-header underflows, zero-length compressed payloads, claimed uncompressed
/// lengths above `20 MiB`, and claimed lengths exceeding the RFC 1951 deflate expansion ceiling.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 0u8 || r.ok == 1u8,
        (r.ok == 1u8) <==> spec_uncompress_header_valid(player_id, header_prefix@, total_size),
        (r.err == UNCOMP_ERR_OK) <==> (r.ok == 1u8),
        (r.err == UNCOMP_ERR_INVALID_PLAYER) <==> (player_id == PLAYERID_INVALID),
        (r.err == UNCOMP_ERR_TOO_SHORT_HEADER) <==> (
            player_id != PLAYERID_INVALID && total_size < 12u32
        ),
        (r.err == UNCOMP_ERR_PREFIX_TRUNCATED) <==> (
            player_id != PLAYERID_INVALID
            && total_size >= 12u32
            && (
                header_prefix@.len() < 12
                || (
                    (header_prefix@[7] & FLAG_COMPRESSED) != 0u8
                    && total_size >= 16u32
                    && header_prefix@.len() < 16
                )
            )
        ),
        (r.err == UNCOMP_ERR_TOO_SHORT_COMPRESSED) <==> (
            player_id != PLAYERID_INVALID
            && total_size >= 12u32
            && header_prefix@.len() >= 12
            && (header_prefix@[7] & FLAG_COMPRESSED) != 0u8
            && total_size < 16u32
        ),
        (r.err == UNCOMP_ERR_EMPTY_COMPRESSED_PAYLOAD) <==> (
            player_id != PLAYERID_INVALID
            && total_size == 16u32
            && header_prefix@.len() >= 16
            && (header_prefix@[7] & FLAG_COMPRESSED) != 0u8
        ),
        (r.err == UNCOMP_ERR_CLAIMED_TOO_LARGE) <==> (
            player_id != PLAYERID_INVALID
            && total_size >= 17u32
            && header_prefix@.len() >= 16
            && (header_prefix@[7] & FLAG_COMPRESSED) != 0u8
            && spec_u32_le(
                header_prefix@[12],
                header_prefix@[13],
                header_prefix@[14],
                header_prefix@[15],
            ) > MAX_UNCOMPRESSED_PACKET
        ),
        (r.err == UNCOMP_ERR_RATIO_EXCEEDED) <==> (
            player_id != PLAYERID_INVALID
            && total_size >= 17u32
            && header_prefix@.len() >= 16
            && (header_prefix@[7] & FLAG_COMPRESSED) != 0u8
            && ({
                let claimed = spec_u32_le(
                    header_prefix@[12],
                    header_prefix@[13],
                    header_prefix@[14],
                    header_prefix@[15],
                );
                claimed <= MAX_UNCOMPRESSED_PACKET
                    && claimed > SMALL_PACKET_GRACE
                    && (claimed as u64)
                        > ((total_size - 16u32) as u64) * MAX_DEFLATE_EXPANSION + MAX_DEFLATE_EXPANSION
            })
        ),
        r.ok == 1u8 ==> (
            r.compressed == if (header_prefix@[7] & FLAG_COMPRESSED) != 0u8 { 1u8 } else { 0u8 }
            && r.stream_deflate == if (header_prefix@[7] & FLAG_STREAM_DEFLATE) != 0u8 { 1u8 } else { 0u8 }
        ),
        (r.ok == 1u8 && r.compressed == 0u8) ==> (
            r.payload_offset == 12u32
            && r.payload_len == total_size - 12u32
            && r.claimed_len == total_size - 12u32
            && r.payload_len <= total_size
        ),
        (r.ok == 1u8 && r.compressed == 1u8) ==> (
            total_size >= 17u32
            && header_prefix.len() >= 16
            && r.payload_offset == 16u32
            && r.payload_len == total_size - 16u32
            && r.payload_len >= 1u32
            && r.payload_len <= total_size
            && r.claimed_len == spec_u32_le(
                header_prefix@[12],
                header_prefix@[13],
                header_prefix@[14],
                header_prefix@[15],
            )
            && r.claimed_len <= MAX_UNCOMPRESSED_PACKET
            && (
                r.claimed_len <= SMALL_PACKET_GRACE
                || (r.claimed_len as u64) <= (r.payload_len as u64) * MAX_DEFLATE_EXPANSION + MAX_DEFLATE_EXPANSION
            )
        ),
))]
pub fn validate_uncompress_header(
    player_id: u32,
    header_prefix: &[u8],
    total_size: u32,
) -> UncompressValidation {
    if player_id == PLAYERID_INVALID {
        return UncompressValidation {
            ok: 0,
            err: UNCOMP_ERR_INVALID_PLAYER,
            compressed: 0,
            stream_deflate: 0,
            claimed_len: 0,
            payload_offset: 0,
            payload_len: 0,
        };
    }
    if total_size < (FRAME_HEADER_LEN as u32) {
        return UncompressValidation {
            ok: 0,
            err: UNCOMP_ERR_TOO_SHORT_HEADER,
            compressed: 0,
            stream_deflate: 0,
            claimed_len: 0,
            payload_offset: 0,
            payload_len: 0,
        };
    }
    if header_prefix.len() < FRAME_HEADER_LEN {
        return UncompressValidation {
            ok: 0,
            err: UNCOMP_ERR_PREFIX_TRUNCATED,
            compressed: 0,
            stream_deflate: 0,
            claimed_len: 0,
            payload_offset: 0,
            payload_len: 0,
        };
    }

    let flags = header_prefix[7];
    let compressed = (flags & FLAG_COMPRESSED) != 0u8;
    let stream_deflate = (flags & FLAG_STREAM_DEFLATE) != 0u8;

    if !compressed {
        return UncompressValidation {
            ok: 1,
            err: UNCOMP_ERR_OK,
            compressed: 0,
            stream_deflate: if stream_deflate { 1 } else { 0 },
            claimed_len: total_size - 12u32,
            payload_offset: 12u32,
            payload_len: total_size - 12u32,
        };
    }

    if total_size < (COMPRESSED_HEADER_LEN as u32) {
        return UncompressValidation {
            ok: 0,
            err: UNCOMP_ERR_TOO_SHORT_COMPRESSED,
            compressed: 1,
            stream_deflate: if stream_deflate { 1 } else { 0 },
            claimed_len: 0,
            payload_offset: 0,
            payload_len: 0,
        };
    }
    if header_prefix.len() < COMPRESSED_HEADER_LEN {
        return UncompressValidation {
            ok: 0,
            err: UNCOMP_ERR_PREFIX_TRUNCATED,
            compressed: 1,
            stream_deflate: if stream_deflate { 1 } else { 0 },
            claimed_len: 0,
            payload_offset: 0,
            payload_len: 0,
        };
    }

    let payload_len = total_size - 16u32;
    if payload_len == 0u32 {
        return UncompressValidation {
            ok: 0,
            err: UNCOMP_ERR_EMPTY_COMPRESSED_PAYLOAD,
            compressed: 1,
            stream_deflate: if stream_deflate { 1 } else { 0 },
            claimed_len: 0,
            payload_offset: 0,
            payload_len: 0,
        };
    }

    let claimed_len = (header_prefix[12] as u32)
        | ((header_prefix[13] as u32) << 8u32)
        | ((header_prefix[14] as u32) << 16u32)
        | ((header_prefix[15] as u32) << 24u32);

    if claimed_len > MAX_UNCOMPRESSED_PACKET {
        return UncompressValidation {
            ok: 0,
            err: UNCOMP_ERR_CLAIMED_TOO_LARGE,
            compressed: 1,
            stream_deflate: if stream_deflate { 1 } else { 0 },
            claimed_len,
            payload_offset: 0,
            payload_len: 0,
        };
    }

    let max_expand = (payload_len as u64) * MAX_DEFLATE_EXPANSION + MAX_DEFLATE_EXPANSION;
    if claimed_len > SMALL_PACKET_GRACE && (claimed_len as u64) > max_expand {
        return UncompressValidation {
            ok: 0,
            err: UNCOMP_ERR_RATIO_EXCEEDED,
            compressed: 1,
            stream_deflate: if stream_deflate { 1 } else { 0 },
            claimed_len,
            payload_offset: 0,
            payload_len: 0,
        };
    }

    UncompressValidation {
        ok: 1,
        err: UNCOMP_ERR_OK,
        compressed: 1,
        stream_deflate: if stream_deflate { 1 } else { 0 },
        claimed_len,
        payload_offset: 16u32,
        payload_len,
    }
}

/// Convenience wrapper validating a full packet buffer slice.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 0u8 || r.ok == 1u8,
        (r.ok == 1u8) <==> (
            packet@.len() <= u32::MAX as int
            && spec_uncompress_header_valid(player_id, packet@, packet@.len() as u32)
        ),
        (r.err == UNCOMP_ERR_OK) <==> (r.ok == 1u8),
        r.err != UNCOMP_ERR_PREFIX_TRUNCATED,
        (r.err == UNCOMP_ERR_INVALID_PLAYER) <==> (
            packet@.len() <= u32::MAX as int && player_id == PLAYERID_INVALID
        ),
        (r.err == UNCOMP_ERR_TOO_SHORT_HEADER) <==> (
            packet@.len() <= u32::MAX as int
            && player_id != PLAYERID_INVALID
            && packet@.len() < 12
        ),
        (r.err == UNCOMP_ERR_TOO_SHORT_COMPRESSED) <==> (
            packet@.len() <= u32::MAX as int
            && player_id != PLAYERID_INVALID
            && 12 <= packet@.len()
            && packet@.len() < 16
            && (packet@[7] & FLAG_COMPRESSED) != 0u8
        ),
        (r.err == UNCOMP_ERR_EMPTY_COMPRESSED_PAYLOAD) <==> (
            player_id != PLAYERID_INVALID
            && packet@.len() == 16
            && (packet@[7] & FLAG_COMPRESSED) != 0u8
        ),
        (r.err == UNCOMP_ERR_CLAIMED_TOO_LARGE) <==> (
            packet@.len() > u32::MAX as int
            || (
                packet@.len() <= u32::MAX as int
                && player_id != PLAYERID_INVALID
                && packet@.len() >= 17
                && (packet@[7] & FLAG_COMPRESSED) != 0u8
                && spec_u32_le(packet@[12], packet@[13], packet@[14], packet@[15]) > MAX_UNCOMPRESSED_PACKET
            )
        ),
        (r.err == UNCOMP_ERR_RATIO_EXCEEDED) <==> (
            packet@.len() <= u32::MAX as int
            && player_id != PLAYERID_INVALID
            && packet@.len() >= 17
            && (packet@[7] & FLAG_COMPRESSED) != 0u8
            && ({
                let claimed = spec_u32_le(packet@[12], packet@[13], packet@[14], packet@[15]);
                claimed <= MAX_UNCOMPRESSED_PACKET
                    && claimed > SMALL_PACKET_GRACE
                    && (claimed as u64)
                        > ((packet@.len() as u32 - 16u32) as u64) * MAX_DEFLATE_EXPANSION + MAX_DEFLATE_EXPANSION
            })
        ),
        (r.ok == 1u8 && r.compressed == 0u8) ==> (
            r.payload_offset == 12u32
            && (r.payload_len as int) == packet@.len() - 12
        ),
        (r.ok == 1u8 && r.compressed == 1u8) ==> (
            packet@.len() >= 17
            && r.payload_offset == 16u32
            && (r.payload_len as int) == packet@.len() - 16
            && r.claimed_len == spec_u32_le(packet@[12], packet@[13], packet@[14], packet@[15])
            && r.claimed_len <= MAX_UNCOMPRESSED_PACKET
        ),
))]
pub fn validate_uncompress_packet(player_id: u32, packet: &[u8]) -> UncompressValidation {
    if packet.len() > (u32::MAX as usize) {
        return UncompressValidation {
            ok: 0,
            err: UNCOMP_ERR_CLAIMED_TOO_LARGE,
            compressed: 0,
            stream_deflate: 0,
            claimed_len: 0,
            payload_offset: 0,
            payload_len: 0,
        };
    }
    validate_uncompress_header(player_id, packet, packet.len() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_table_matches_verified_builder_and_verify_crc_table() {
        let mut built = [0u32; CRC_SLICE8_LEN];
        fill_crc_tables(&mut built);
        assert_eq!(CRC_TABLES, built);

        let built_vec = build_crc_tables_vec();
        assert_eq!(built_vec.as_slice(), &CRC_TABLES[..]);

        assert!(verify_crc_table(&CRC_TABLES[..256]));
        assert!(!verify_crc_table(&CRC_TABLES[..255]));
        assert!(!verify_crc_table(&CRC_TABLES[..257]));

        let mut bad = [0u32; 256];
        bad.copy_from_slice(&CRC_TABLES[..256]);
        bad[123] ^= 1;
        assert!(!verify_crc_table(&bad));

        // Known IEEE 802.3 T0 spot checks (seed 0, polynomial 0xEDB88320).
        assert_eq!(CRC_TABLES[0], 0);
        assert_eq!(CRC_TABLES[1], 0x7707_3096);
        assert_eq!(CRC_TABLES[255], 0x2D02_EF8D);
    }

    #[test]
    fn slice8_matches_reference_all_lengths_0_to_2048_and_alignments() {
        // Deterministic xorshift64* stream.
        let mut buf = vec![0u8; 2064];
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        for b in &mut buf {
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            *b = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 56) as u8;
        }

        let max_len = if cfg!(miri) { 96 } else { 2048 };
        let align_max_len = if cfg!(miri) { 32 } else { 128 };

        // Exact lengths 0..=max_len at alignment 0.
        for len in 0..=max_len {
            let s = &buf[..len];
            let r_ref = crc_reference(s);
            let r_s8 = crc_slice8(s);
            assert_eq!(r_s8, r_ref, "mismatch at len={len}");
        }

        // All sub-alignments 0..8 across lengths 0..=align_max_len.
        for off in 0..8 {
            for len in 0..=align_max_len {
                let s = &buf[off..off + len];
                assert_eq!(
                    crc_slice8(s),
                    crc_reference(s),
                    "mismatch at off={off} len={len}"
                );
            }
        }
    }

    #[test]
    fn slice8_matches_reference_edge_patterns_and_nonzero_init() {
        let zeros = vec![0u8; 519];
        assert_eq!(crc_slice8(&zeros), 0);
        assert_eq!(crc_reference(&zeros), 0);

        let ones = vec![0xFFu8; 519];
        assert_eq!(crc_slice8(&ones), crc_reference(&ones));

        let alt: Vec<u8> = (0..519).map(|i| if i % 2 == 0 { 0xAA } else { 0x55 }).collect();
        assert_eq!(crc_slice8(&alt), crc_reference(&alt));

        // Verify chunked streaming continuity with non-zero initial CRC seed.
        let full = crc_slice8(&alt);
        let part1 = crc_slice8_range(&alt, 0, 137, 0);
        let part2 = crc_slice8_range(&alt, 137, alt.len(), part1);
        assert_eq!(part2, full);
        assert_eq!(
            crc_slice8_range(&alt, 5, 290, 0xCAFE_BABE),
            crc_reference_range(&alt, 5, 290, 0xCAFE_BABE)
        );
    }

    #[test]
    fn validate_net_frame_checks_length_magic_and_be_crc16() {
        assert_eq!(validate_net_frame(&[]).err, FRAME_ERR_TOO_SHORT);
        assert_eq!(validate_net_frame(&[FRAME_MAGIC; 11]).err, FRAME_ERR_TOO_SHORT);

        let mut bad_magic = vec![0u8; 16];
        bad_magic[0] = b'X';
        assert_eq!(validate_net_frame(&bad_magic).err, FRAME_ERR_BAD_MAGIC);

        let mut frame = vec![0u8; 32];
        frame[0] = FRAME_MAGIC;
        for (i, b) in frame[3..].iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37).wrapping_add(11);
        }
        let crc16 = crc_slice8(&frame[3..]) as u16;
        frame[1] = (crc16 >> 8) as u8;
        frame[2] = (crc16 & 0xFF) as u8;

        let v = validate_net_frame(&frame);
        assert_eq!(v.ok, 1);
        assert_eq!(v.err, FRAME_ERR_OK);
        assert_eq!(v.expected_crc16, crc16);
        assert_eq!(v.actual_crc16, crc16);
        assert_eq!(v.payload_len, 20);

        frame[31] ^= 0x01;
        let bad = validate_net_frame(&frame);
        assert_eq!(bad.ok, 0);
        assert_eq!(bad.err, FRAME_ERR_CRC_MISMATCH);
        assert_eq!(bad.expected_crc16, crc16);
        assert_ne!(bad.actual_crc16, crc16);
    }

    #[test]
    fn validate_uncompress_header_enforces_bounds_and_expansion_ceiling() {
        // Invalid player ID.
        let hdr = [0u8; 24];
        assert_eq!(
            validate_uncompress_header(PLAYERID_INVALID, &hdr, 24).err,
            UNCOMP_ERR_INVALID_PLAYER
        );

        // Header too short (< 12).
        assert_eq!(
            validate_uncompress_header(1, &hdr, 11).err,
            UNCOMP_ERR_TOO_SHORT_HEADER
        );
        assert_eq!(
            validate_uncompress_header(1, &hdr[..11], 12).err,
            UNCOMP_ERR_PREFIX_TRUNCATED
        );

        // Uncompressed valid (exact 12 bytes => 0 payload, and 20 bytes => 8 payload).
        let u0 = validate_uncompress_header(1, &hdr, 12);
        assert_eq!(u0.ok, 1);
        assert_eq!(u0.compressed, 0);
        assert_eq!(u0.payload_offset, 12);
        assert_eq!(u0.payload_len, 0);

        let u1 = validate_uncompress_header(1, &hdr, 20);
        assert_eq!(u1.ok, 1);
        assert_eq!(u1.payload_len, 8);

        // Compressed too short (< 16) — prevents size - 16 underflow.
        let mut comp = [0u8; 20];
        comp[7] = FLAG_COMPRESSED;
        assert_eq!(
            validate_uncompress_header(1, &comp, 15).err,
            UNCOMP_ERR_TOO_SHORT_COMPRESSED
        );
        // Compressed with zero payload bytes (size == 16).
        assert_eq!(
            validate_uncompress_header(1, &comp, 16).err,
            UNCOMP_ERR_EMPTY_COMPRESSED_PAYLOAD
        );

        // Claimed uncompressed length > 20 MiB.
        let over = MAX_UNCOMPRESSED_PACKET + 1;
        comp[12..16].copy_from_slice(&over.to_le_bytes());
        assert_eq!(
            validate_uncompress_header(1, &comp, 2000).err,
            UNCOMP_ERR_CLAIMED_TOO_LARGE
        );

        // Tiny compressed payload claiming 20 MiB exceeds RFC 1951 expansion bound.
        comp[12..16].copy_from_slice(&MAX_UNCOMPRESSED_PACKET.to_le_bytes());
        assert_eq!(
            validate_uncompress_header(1, &comp, 20).err,
            UNCOMP_ERR_RATIO_EXCEEDED
        );

        // Sufficient compressed payload for 20 MiB passes cleanly.
        let min_payload = (MAX_UNCOMPRESSED_PACKET as u64 / MAX_DEFLATE_EXPANSION) as u32;
        let ok_big = validate_uncompress_header(1, &comp, 16 + min_payload);
        assert_eq!(ok_big.ok, 1);
        assert_eq!(ok_big.compressed, 1);
        assert_eq!(ok_big.claimed_len, MAX_UNCOMPRESSED_PACKET);
        assert_eq!(ok_big.payload_offset, 16);
        assert_eq!(ok_big.payload_len, min_payload);

        // Small packet (<= 64 KiB) with tiny compressed payload passes grace rule.
        comp[7] = FLAG_COMPRESSED | FLAG_STREAM_DEFLATE;
        comp[12..16].copy_from_slice(&SMALL_PACKET_GRACE.to_le_bytes());
        let ok_small = validate_uncompress_header(7, &comp, 17);
        assert_eq!(ok_small.ok, 1);
        assert_eq!(ok_small.compressed, 1);
        assert_eq!(ok_small.stream_deflate, 1);
        assert_eq!(ok_small.claimed_len, SMALL_PACKET_GRACE);
        assert_eq!(ok_small.payload_len, 1);

        // Full packet wrapper matches.
        let pkt = vec![0u8; 12];
        assert_eq!(validate_uncompress_packet(1, &pkt).ok, 1);
    }

    /// Independent table-free bit-by-bit CRC-32 oracle (polynomial 0xEDB88320).
    fn bitwise_crc_oracle(data: &[u8], init: u32) -> u32 {
        let mut crc = init;
        for &b in data {
            crc ^= b as u32;
            for _ in 0..8 {
                if (crc & 1) != 0 {
                    crc = (crc >> 1) ^ 0xEDB8_8320;
                } else {
                    crc >>= 1;
                }
            }
        }
        crc
    }

    #[test]
    fn independent_bitwise_oracle_and_ieee_check_vector() {
        // Standard IEEE 802.3 CRC-32 check value for ASCII "123456789" is 0xCBF43926
        // (same reflected polynomial 0xEDB88320, seeded with 0xFFFFFFFF and inverted at end).
        let ieee_std = crc_slice8_range(b"123456789", 0, 9, 0xFFFF_FFFF) ^ 0xFFFF_FFFF;
        assert_eq!(ieee_std, 0xCBF4_3926);

        // NWN CRCBlock semantics (seed 0, no final invert) match table-free bitwise oracle.
        assert_eq!(crc_slice8(b""), 0);
        assert_eq!(crc_slice8(b"123456789"), bitwise_crc_oracle(b"123456789", 0));

        for byte in 0u8..=255 {
            let one = [byte];
            assert_eq!(crc_slice8(&one), bitwise_crc_oracle(&one, 0));
        }
        for seed in [0u32, 1, 0x1234_5678, 0xFFFF_FFFF] {
            let sample: Vec<u8> = (0..=64u8).map(|i| i.wrapping_mul(73).wrapping_add(19)).collect();
            for len in 0..=sample.len() {
                assert_eq!(
                    crc_slice8_range(&sample, 0, len, seed),
                    bitwise_crc_oracle(&sample[..len], seed),
                    "bitwise mismatch at seed={seed:#x} len={len}"
                );
            }
        }
    }

    #[test]
    fn header_and_frame_integer_boundaries() {
        // Exact 12-byte minimal valid frame (zero payload bytes).
        let mut min_frame = [0u8; FRAME_HEADER_LEN];
        min_frame[0] = FRAME_MAGIC;
        min_frame[3..].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let min_crc16 = bitwise_crc_oracle(&min_frame[3..], 0) as u16;
        min_frame[1] = (min_crc16 >> 8) as u8;
        min_frame[2] = (min_crc16 & 0xFF) as u8;
        let vf = validate_net_frame(&min_frame);
        assert_eq!(vf.ok, 1);
        assert_eq!(vf.payload_len, 0);

        // Uncompress header boundaries: size 0, 1, 11, u32::MAX; stream bit without compressed bit.
        let mut hdr = [0u8; 16];
        assert_eq!(validate_uncompress_header(0, &hdr, 0).err, UNCOMP_ERR_TOO_SHORT_HEADER);
        assert_eq!(validate_uncompress_header(0, &hdr, 1).err, UNCOMP_ERR_TOO_SHORT_HEADER);
        assert_eq!(validate_uncompress_header(0, &hdr, 11).err, UNCOMP_ERR_TOO_SHORT_HEADER);

        hdr[7] = FLAG_STREAM_DEFLATE; // compressed bit clear -> treated as uncompressed.
        let stream_uncomp = validate_uncompress_header(0, &hdr, u32::MAX);
        assert_eq!(stream_uncomp.ok, 1);
        assert_eq!(stream_uncomp.compressed, 0);
        assert_eq!(stream_uncomp.payload_len, u32::MAX - 12);

        // Compressed exact ratio boundary: payload_len = 100 -> max_expand = 101 * 1032 = 104_232.
        hdr[7] = FLAG_COMPRESSED;
        let exact_bound = (100u64 * MAX_DEFLATE_EXPANSION + MAX_DEFLATE_EXPANSION) as u32;
        hdr[12..16].copy_from_slice(&exact_bound.to_le_bytes());
        assert_eq!(validate_uncompress_header(1, &hdr, 116).ok, 1);
        hdr[12..16].copy_from_slice(&(exact_bound + 1).to_le_bytes());
        assert_eq!(validate_uncompress_header(1, &hdr, 116).err, UNCOMP_ERR_RATIO_EXCEEDED);

        // Compressed claimed_len == 0 and u32::MAX, plus truncated prefix len == 15.
        hdr[12..16].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(validate_uncompress_header(1, &hdr, 17).ok, 1);
        assert_eq!(validate_uncompress_header(1, &hdr[..15], 17).err, UNCOMP_ERR_PREFIX_TRUNCATED);
        hdr[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(validate_uncompress_header(1, &hdr, u32::MAX).err, UNCOMP_ERR_CLAIMED_TOO_LARGE);
    }

    #[test]
    fn slice8_nonzero_start_alignment_matrix_matches_bitwise_oracle() {
        let mut buf = vec![0u8; 64];
        let mut x: u64 = 0xD1B5_4A32_D192_ED03;
        for b in &mut buf {
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            *b = (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 56) as u8;
        }

        // Exercise every start alignment `start % 8 in 0..8` crossed with tail lengths `0..=16`
        // (and +16/+24 multi-block lengths) with zero and non-zero initial CRC seeds.
        let seeds = [0u32, 0xA5A5_5A5A, 0xFFFF_FFFF];
        for &seed in &seeds {
            for start in 0..8usize {
                for len in 0..=24usize {
                    let end = start + len;
                    let got = crc_slice8_range(&buf, start, end, seed);
                    let expected = bitwise_crc_oracle(&buf[start..end], seed);
                    assert_eq!(
                        got, expected,
                        "mismatch at seed={seed:#x} start={start} len={len}"
                    );
                }
            }
            // Also verify split concatenation identity across non-zero start boundaries.
            let full = crc_slice8_range(&buf, 3, 51, seed);
            for split in 3..=51usize {
                let first = crc_slice8_range(&buf, 3, split, seed);
                let second = crc_slice8_range(&buf, split, 51, first);
                assert_eq!(second, full, "concat mismatch at seed={seed:#x} split={split}");
            }
        }
    }

    #[test]
    fn validate_net_frame_single_bit_flips_and_upper16_crc_invariance() {
        let mut frame = vec![0u8; 29];
        frame[0] = FRAME_MAGIC;
        for (i, b) in frame[3..].iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(53).wrapping_add(7);
        }
        let full_crc32 = bitwise_crc_oracle(&frame[3..], 0);
        // Ensure the 32-bit CRC actually has non-zero upper 16 bits, proving validate_net_frame
        // checks strictly the low 16 bits (ignoring upper 16 bits) per CNetLayerInternal::CRCVerifyFrame.
        assert_ne!(full_crc32 >> 16, 0, "test vector must have non-zero upper 16 CRC bits");
        let crc16 = (full_crc32 & 0xFFFF) as u16;
        frame[1] = (crc16 >> 8) as u8;
        frame[2] = (crc16 & 0xFF) as u8;

        let ok_res = validate_net_frame(&frame);
        assert_eq!(ok_res.ok, 1);
        assert_eq!(ok_res.err, FRAME_ERR_OK);
        assert_eq!(ok_res.expected_crc16, crc16);
        assert_eq!(ok_res.actual_crc16, crc16);
        assert_eq!(ok_res.payload_len, (frame.len() - FRAME_HEADER_LEN) as u32);

        // Single-bit flips across header CRC bytes [1, 2], first hashed byte [3], header tail [11],
        // and final payload byte MUST every time trigger FRAME_ERR_CRC_MISMATCH.
        let last = frame.len() - 1;
        for idx in [1usize, 2, 3, 11, last] {
            for bit in 0..8u8 {
                let mut mutated = frame.clone();
                mutated[idx] ^= 1u8 << bit;
                let r = validate_net_frame(&mutated);
                assert_eq!(r.ok, 0, "bit flip at byte {idx} bit {bit} must fail");
                assert_eq!(
                    r.err, FRAME_ERR_CRC_MISMATCH,
                    "bit flip at byte {idx} bit {bit} must report CRC mismatch"
                );
                assert_ne!(r.expected_crc16, r.actual_crc16);
            }
        }
    }

    #[test]
    fn validate_uncompress_header_prefix_longer_than_total_and_grace_plus_one_boundary() {
        // Oversized header_prefix (`header_prefix.len() > total_size`) must still enforce `total_size`.
        let mut big_prefix = [0u8; 32];
        big_prefix[7] = FLAG_COMPRESSED;
        big_prefix[12..16].copy_from_slice(&128u32.to_le_bytes());

        assert_eq!(
            validate_uncompress_header(1, &big_prefix, 11).err,
            UNCOMP_ERR_TOO_SHORT_HEADER
        );
        assert_eq!(
            validate_uncompress_header(1, &big_prefix, 15).err,
            UNCOMP_ERR_TOO_SHORT_COMPRESSED
        );
        assert_eq!(
            validate_uncompress_header(1, &big_prefix, 16).err,
            UNCOMP_ERR_EMPTY_COMPRESSED_PAYLOAD
        );
        let ok_17 = validate_uncompress_header(1, &big_prefix, 17);
        assert_eq!(ok_17.ok, 1);
        assert_eq!(ok_17.payload_offset, 16);
        assert_eq!(ok_17.payload_len, 1);

        // Uncompressed packet with header_prefix.len() > total_size uses total_size for payload_len.
        big_prefix[7] = 0;
        let ok_12 = validate_uncompress_header(1, &big_prefix, 12);
        assert_eq!(ok_12.ok, 1);
        assert_eq!(ok_12.payload_offset, 12);
        assert_eq!(ok_12.payload_len, 0);

        // Exact SMALL_PACKET_GRACE + 1 (= 65_537) ratio boundary:
        //   payload_len = 62 -> max_expand = 63 * 1032 = 65_016 < 65_537  (REJECTED)
        //   payload_len = 63 -> max_expand = 64 * 1032 = 66_048 >= 65_537 (ACCEPTED)
        //   payload_len = 64 -> max_expand = 65 * 1032 = 67_080 >= 65_537 (ACCEPTED)
        let mut hdr = [0u8; 16];
        hdr[7] = FLAG_COMPRESSED;
        let grace_plus_one = SMALL_PACKET_GRACE + 1;
        hdr[12..16].copy_from_slice(&grace_plus_one.to_le_bytes());

        assert_eq!(
            validate_uncompress_header(1, &hdr, 16 + 62).err,
            UNCOMP_ERR_RATIO_EXCEEDED
        );
        let p63 = validate_uncompress_header(1, &hdr, 16 + 63);
        assert_eq!(p63.ok, 1);
        assert_eq!(p63.payload_len, 63);
        assert_eq!(p63.claimed_len, grace_plus_one);

        let p64 = validate_uncompress_header(1, &hdr, 16 + 64);
        assert_eq!(p64.ok, 1);
        assert_eq!(p64.payload_len, 64);

        // Exact ceiling at payload_len = 63 (66_048 ok, 66_049 rejected) and 64 (67_080 ok, 67_081 rejected).
        let cap63 = (63u64 * MAX_DEFLATE_EXPANSION + MAX_DEFLATE_EXPANSION) as u32;
        hdr[12..16].copy_from_slice(&cap63.to_le_bytes());
        assert_eq!(validate_uncompress_header(1, &hdr, 16 + 63).ok, 1);
        hdr[12..16].copy_from_slice(&(cap63 + 1).to_le_bytes());
        assert_eq!(
            validate_uncompress_header(1, &hdr, 16 + 63).err,
            UNCOMP_ERR_RATIO_EXCEEDED
        );

        let cap64 = (64u64 * MAX_DEFLATE_EXPANSION + MAX_DEFLATE_EXPANSION) as u32;
        hdr[12..16].copy_from_slice(&cap64.to_le_bytes());
        assert_eq!(validate_uncompress_header(1, &hdr, 16 + 64).ok, 1);
        hdr[12..16].copy_from_slice(&(cap64 + 1).to_le_bytes());
        assert_eq!(
            validate_uncompress_header(1, &hdr, 16 + 64).err,
            UNCOMP_ERR_RATIO_EXCEEDED
        );
    }
}
