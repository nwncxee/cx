//! Verus-verified ELF64 build-id, `/proc/self/maps` image-extent, and PE32+ CodeView `RSDS`
//! identity parsers (`managed/Framework/EngineLayout.cs`, `managed/Framework/SymbolMap.cs`).
//!
//! Guarantees bounds-safe, overflow-free parsing with strict forward progress on arbitrary
//! untrusted executable headers, ELF notes, and process map dumps.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_NOTE_BYTES: usize = 1_048_576;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ELF_HDR_BYTES: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ELF_PHDR_MIN_BYTES: usize = 56;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PE_MIN_OPT_AND_COFF: usize = 264;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ElfHeaderInfo {
    pub phoff: u64,
    pub phentsize: u16,
    pub phnum: u16,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ElfPhdrNote {
    pub offset: u64,
    pub size: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MapsImageRange {
    pub lo: u64,
    pub hi: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PeHeaderInfo {
    pub size_of_image: u32,
    pub time_date_stamp: u32,
    pub debug_rva: u32,
    pub debug_size: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExElfHeaderInfo(ElfHeaderInfo);

    #[verifier::external_type_specification]
    pub struct ExElfPhdrNote(ElfPhdrNote);

    #[verifier::external_type_specification]
    pub struct ExMapsImageRange(MapsImageRange);

    #[verifier::external_type_specification]
    pub struct ExPeHeaderInfo(PeHeaderInfo);
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 2 <= b.len(),
    ensures
        true,
))]
fn read_u16_le(b: &[u8], off: usize) -> u16 {
    (b[off] as u16) | ((b[off + 1] as u16) << 8)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        true,
))]
fn read_u32_le(b: &[u8], off: usize) -> u32 {
    (b[off] as u32)
        | ((b[off + 1] as u32) << 8)
        | ((b[off + 2] as u32) << 16)
        | ((b[off + 3] as u32) << 24)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 8 <= b.len(),
    ensures
        true,
))]
fn read_u64_le(b: &[u8], off: usize) -> u64 {
    (read_u32_le(b, off) as u64) | ((read_u32_le(b, off + 4) as u64) << 32)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        d < 16,
    ensures
        true,
))]
const fn hex_digit_lower(d: u8) -> u8 {
    if d < 10 { b'0' + d } else { b'a' + (d - 10) }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        d < 16,
    ensures
        true,
))]
const fn hex_digit_upper(d: u8) -> u8 {
    if d < 10 { b'0' + d } else { b'A' + (d - 10) }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(out).len() == old(out).len() + 2,
))]
fn push_hex_u8_upper(out: &mut Vec<u8>, b: u8) {
    out.push(hex_digit_upper(b / 16));
    out.push(hex_digit_upper(b % 16));
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(out).len() == old(out).len() + 4,
))]
fn push_hex_u16_upper(out: &mut Vec<u8>, v: u16) {
    push_hex_u8_upper(out, ((v >> 8) & 0xFF) as u8);
    push_hex_u8_upper(out, (v & 0xFF) as u8);
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(out).len() == old(out).len() + 8,
))]
fn push_hex_u32_upper(out: &mut Vec<u8>, v: u32) {
    push_hex_u16_upper(out, ((v >> 16) & 0xFFFF) as u16);
    push_hex_u16_upper(out, (v & 0xFFFF) as u16);
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(out).len() >= old(out).len() + 1,
))]
fn push_dec_u32(out: &mut Vec<u8>, v: u32) {
    if v == 0 {
        out.push(b'0');
        return;
    }
    let mut rev: Vec<u8> = Vec::new();
    let mut rem = v;
    while rem > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                (rev.len() == 0 ==> rem == v && rem > 0),
                (rev.len() == 1 ==> rem <= 429_496_729u32),
                (rev.len() == 2 ==> rem <= 42_949_672u32),
                (rev.len() == 3 ==> rem <= 4_294_967u32),
                (rev.len() == 4 ==> rem <= 429_496u32),
                (rev.len() == 5 ==> rem <= 42_949u32),
                (rev.len() == 6 ==> rem <= 4_294u32),
                (rev.len() == 7 ==> rem <= 429u32),
                (rev.len() == 8 ==> rem <= 42u32),
                (rev.len() == 9 ==> rem <= 4u32),
                (rev.len() == 10 ==> rem == 0),
                rev.len() <= 10,
            ]);
            verus_builtin::decreases(rem);
        });
        let digit = (rem % 10) as u8;
        rev.push(b'0' + digit);
        rem = rem / 10;
    }
    let mut k = rev.len();
    while k > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= rev.len(),
                rev.len() >= 1,
                out.len() == old(out).len() + (rev.len() - k),
            ]);
            verus_builtin::decreases(k);
        });
        k = k - 1;
        out.push(rev[k]);
    }
}

/// Parse an ELF64 little-endian header, returning program header table location and bounds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            56 <= r.unwrap().phentsize && r.unwrap().phentsize <= 256
            && r.unwrap().phnum <= 4096
        ),
))]
pub fn parse_elf64_header(hdr: &[u8]) -> Option<ElfHeaderInfo> {
    if hdr.len() < ELF_HDR_BYTES {
        return None;
    }
    if hdr[0] != 0x7F || hdr[1] != b'E' || hdr[2] != b'L' || hdr[3] != b'F' {
        return None;
    }
    if hdr[4] != 2 || hdr[5] != 1 {
        return None;
    }
    let phoff = read_u64_le(hdr, 0x20);
    let phentsize = read_u16_le(hdr, 0x36);
    let phnum = read_u16_le(hdr, 0x38);
    if phentsize < 56 || phentsize > 256 || phnum > 4096 {
        return None;
    }
    Some(ElfHeaderInfo {
        phoff,
        phentsize,
        phnum,
    })
}

/// Parse one ELF64 program header entry, returning `Some` iff `p_type == PT_NOTE` (4)
/// and `0 < size <= MAX_NOTE_BYTES`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (0 < r.unwrap().size && r.unwrap().size <= MAX_NOTE_BYTES as u64),
))]
pub fn parse_elf64_pt_note(phdr: &[u8]) -> Option<ElfPhdrNote> {
    if phdr.len() < ELF_PHDR_MIN_BYTES {
        return None;
    }
    if read_u32_le(phdr, 0) != 4 {
        return None;
    }
    let offset = read_u64_le(phdr, 0x08);
    let size = read_u64_le(phdr, 0x20);
    if size == 0 || size > MAX_NOTE_BYTES as u64 {
        return None;
    }
    Some(ElfPhdrNote { offset, size })
}

/// Extract ELF `NT_GNU_BUILD_ID` (`type == 3`, `"GNU\0"`) as lowercase ASCII hex bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap().len() >= 2,
))]
pub fn parse_gnu_build_id(notes: &[u8]) -> Option<Vec<u8>> {
    let n = notes.len();
    let mut p: usize = 0;
    while p <= n && n - p >= 12 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                p <= n,
                n == notes.len(),
            ]);
            verus_builtin::decreases(n - p);
        });
        let namesz = read_u32_le(notes, p) as usize;
        let descsz = read_u32_le(notes, p + 4) as usize;
        let ntype = read_u32_le(notes, p + 8);
        if namesz > MAX_NOTE_BYTES || descsz > MAX_NOTE_BYTES {
            return None;
        }
        let name = p + 12;
        let name_aligned = ((namesz + 3) / 4) * 4;
        let desc_aligned = ((descsz + 3) / 4) * 4;
        if name_aligned > n - name {
            return None;
        }
        let desc = name + name_aligned;
        if descsz > n - desc {
            return None;
        }
        if ntype == 3 && namesz == 4 && descsz > 0 && notes[name] == b'G' && notes[name + 1] == b'N' {
            let mut out: Vec<u8> = Vec::new();
            let mut k: usize = 0;
            while k < descsz {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        k <= descsz,
                        descsz > 0,
                        desc + descsz <= n,
                        n == notes.len(),
                        out.len() == k * 2,
                    ]);
                    verus_builtin::decreases(descsz - k);
                });
                let b = notes[desc + k];
                out.push(hex_digit_lower(b / 16));
                out.push(hex_digit_lower(b % 16));
                k = k + 1;
            }
            return Some(out);
        }
        if desc_aligned > n - desc {
            return None;
        }
        p = desc + desc_aligned;
    }
    None
}

/// True when `line` has exactly 5 ASCII space-delimited tokens (matching `EngineLayout.IsAnonymous`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn is_anonymous_maps_line(line: &[u8]) -> bool {
    let n = line.len();
    let mut i: usize = 0;
    let mut count: usize = 0;
    let mut in_tok = false;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == line.len(),
                count <= i,
            ]);
            verus_builtin::decreases(n - i);
        });
        if line[i] == b' ' {
            in_tok = false;
        } else if !in_tok {
            in_tok = true;
            count = count + 1;
        }
        i = i + 1;
    }
    count == 5
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn parse_hex_u64_slice(s: &[u8]) -> Option<u64> {
    if s.len() == 0 || s.len() > 16 {
        return None;
    }
    let mut val: u64 = 0;
    let mut i: usize = 0;
    while i < s.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= s.len(),
                s.len() <= 16,
            ]);
            verus_builtin::decreases(s.len() - i);
        });
        let c = s[i];
        let d: u64 = if c >= b'0' && c <= b'9' {
            (c - b'0') as u64
        } else if c >= b'a' && c <= b'f' {
            (c - b'a' + 10) as u64
        } else if c >= b'A' && c <= b'F' {
            (c - b'A' + 10) as u64
        } else {
            return None;
        };
        if val > (u64::MAX - d) / 16 {
            return None;
        }
        val = val * 16 + d;
        i = i + 1;
    }
    Some(val)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn slice_ends_with(hay: &[u8], suffix: &[u8]) -> bool {
    let hl = hay.len();
    let sl = suffix.len();
    if sl > hl {
        return false;
    }
    let start = hl - sl;
    let mut i: usize = 0;
    while i < sl {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= sl,
                start + sl == hl,
                hl == hay.len(),
                sl == suffix.len(),
            ]);
            verus_builtin::decreases(sl - i);
        });
        if hay[start + i] != suffix[i] {
            return false;
        }
        i = i + 1;
    }
    true
}

/// Extract main executable extent (including immediately-adjacent anonymous `.bss` mapping)
/// from `/proc/self/maps` bytes (matching `EngineLayout.ImageRangeFromMaps`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.lo <= r.hi,
))]
pub fn parse_maps_image_range(maps: &[u8], exe_path: &[u8]) -> MapsImageRange {
    if exe_path.len() == 0 {
        return MapsImageRange { lo: 0, hi: 0 };
    }
    let n = maps.len();
    let mut lo_out: u64 = 0;
    let mut hi_out: u64 = 0;
    let mut pos: usize = 0;
    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == maps.len(),
                lo_out <= hi_out,
            ]);
            verus_builtin::decreases(n - pos);
        });
        let line_start = pos;
        let mut line_end = pos;
        while line_end < n && maps[line_end] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    line_start <= line_end && line_end <= n,
                    n == maps.len(),
                ]);
                verus_builtin::decreases(n - line_end);
            });
            line_end = line_end + 1;
        }
        let next_pos = if line_end < n { line_end + 1 } else { n };
        let clean_end = if line_end > line_start && maps[line_end - 1] == b'\r' {
            line_end - 1
        } else {
            line_end
        };
        let line = &maps[line_start..clean_end];
        let mine = slice_ends_with(line, exe_path);
        if mine || (hi_out != 0 && is_anonymous_maps_line(line)) {
            let mut dash = line.len();
            let mut sp = line.len();
            let mut k: usize = 0;
            while k < line.len() {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        k <= line.len(),
                        dash <= line.len(),
                        sp <= line.len(),
                    ]);
                    verus_builtin::decreases(line.len() - k);
                });
                let c = line[k];
                if c == b'-' && dash == line.len() {
                    dash = k;
                } else if c == b' ' && sp == line.len() {
                    sp = k;
                    break;
                }
                k = k + 1;
            }
            if dash < line.len() && sp < line.len() && dash < sp {
                if let (Some(lo), Some(hi)) = (
                    parse_hex_u64_slice(&line[0..dash]),
                    parse_hex_u64_slice(&line[dash + 1..sp]),
                ) {
                    if !mine {
                        if lo == hi_out && hi >= lo_out {
                            hi_out = hi;
                        }
                    } else if lo <= hi {
                        if lo_out == 0 || lo < lo_out {
                            lo_out = lo;
                        }
                        if hi > hi_out {
                            hi_out = hi;
                        }
                    }
                }
            }
        }
        pos = next_pos;
    }
    MapsImageRange {
        lo: lo_out,
        hi: hi_out,
    }
}

/// Parse a mapped PE32+ header, returning `SizeOfImage`, COFF `TimeDateStamp`, and `IMAGE_DIRECTORY_ENTRY_DEBUG`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn parse_pe32_plus_header(bytes: &[u8]) -> Option<PeHeaderInfo> {
    let n = bytes.len();
    if n < PE_MIN_OPT_AND_COFF + 0x40 {
        return None;
    }
    if bytes[0] != b'M' || bytes[1] != b'Z' {
        return None;
    }
    let lfanew = read_u32_le(bytes, 0x3C) as usize;
    if lfanew < 0x40 || lfanew > n - PE_MIN_OPT_AND_COFF {
        return None;
    }
    if bytes[lfanew] != b'P'
        || bytes[lfanew + 1] != b'E'
        || bytes[lfanew + 2] != 0
        || bytes[lfanew + 3] != 0
    {
        return None;
    }
    let time_date_stamp = read_u32_le(bytes, lfanew + 8);
    let opt = lfanew + 24;
    if read_u16_le(bytes, opt) != 0x020B {
        return None;
    }
    let size_of_image = read_u32_le(bytes, opt + 56);
    if read_u32_le(bytes, opt + 108) <= 6 {
        return None;
    }
    let debug_rva = read_u32_le(bytes, opt + 160);
    let debug_size = read_u32_le(bytes, opt + 164);
    Some(PeHeaderInfo {
        size_of_image,
        time_date_stamp,
        debug_rva,
        debug_size,
    })
}

/// Scan `IMAGE_DIRECTORY_ENTRY_DEBUG` inside a mapped PE32+ image for a CodeView `RSDS` record
/// and format uppercase GUID + decimal age (`EngineLayout.WindowsKey`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap().len() >= 33,
))]
pub fn parse_pe_codeview_rsds(image: &[u8], dbg_rva: u32, dbg_size: u32) -> Option<Vec<u8>> {
    let n = image.len();
    let rva = dbg_rva as usize;
    let dsize = dbg_size as usize;
    if rva >= n || dsize > n - rva {
        return None;
    }
    let mut i: usize = 0;
    while i <= dsize && dsize - i >= 28 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= dsize,
                rva + dsize <= n,
                n == image.len(),
            ]);
            verus_builtin::decreases(dsize - i);
        });
        let e = rva + i;
        if read_u32_le(image, e + 12) == 2 {
            let cv = read_u32_le(image, e + 20) as usize;
            if cv <= n
                && n - cv >= 24
                && image[cv] == b'R'
                && image[cv + 1] == b'S'
                && image[cv + 2] == b'D'
                && image[cv + 3] == b'S'
            {
                let d1 = read_u32_le(image, cv + 4);
                let d2 = read_u16_le(image, cv + 8);
                let d3 = read_u16_le(image, cv + 10);
                let age = read_u32_le(image, cv + 20);
                let mut out: Vec<u8> = Vec::new();
                push_hex_u32_upper(&mut out, d1);
                push_hex_u16_upper(&mut out, d2);
                push_hex_u16_upper(&mut out, d3);
                let mut k: usize = 12;
                while k < 20 {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            12 <= k && k <= 20,
                            cv + 24 <= n,
                            n == image.len(),
                            out.len() == 16 + (k - 12) * 2,
                        ]);
                        verus_builtin::decreases(20 - k);
                    });
                    push_hex_u8_upper(&mut out, image[cv + k]);
                    k = k + 1;
                }
                push_dec_u32(&mut out, age);
                return Some(out);
            }
        }
        i = i + 28;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elf_header_pt_note_and_gnu_build_id() {
        let mut hdr = vec![0u8; 64];
        hdr[0..4].copy_from_slice(b"\x7fELF");
        hdr[4] = 2;
        hdr[5] = 1;
        hdr[0x20..0x28].copy_from_slice(&64u64.to_le_bytes());
        hdr[0x36..0x38].copy_from_slice(&56u16.to_le_bytes());
        hdr[0x38..0x3A].copy_from_slice(&2u16.to_le_bytes());
        let info = parse_elf64_header(&hdr).unwrap();
        assert_eq!(info, ElfHeaderInfo { phoff: 64, phentsize: 56, phnum: 2 });

        let mut ph = vec![0u8; 56];
        ph[0..4].copy_from_slice(&4u32.to_le_bytes());
        ph[0x08..0x10].copy_from_slice(&0x200u64.to_le_bytes());
        ph[0x20..0x28].copy_from_slice(&32u64.to_le_bytes());
        assert_eq!(parse_elf64_pt_note(&ph), Some(ElfPhdrNote { offset: 0x200, size: 32 }));

        // Note 1 (type=1, ABI tag), Note 2 (type=3, GNU build id 0xAB,0xCD,0x01,0x23)
        let mut notes = Vec::new();
        notes.extend_from_slice(&4u32.to_le_bytes());
        notes.extend_from_slice(&4u32.to_le_bytes());
        notes.extend_from_slice(&1u32.to_le_bytes());
        notes.extend_from_slice(b"GNU\0");
        notes.extend_from_slice(&[1, 0, 0, 0]);
        notes.extend_from_slice(&4u32.to_le_bytes());
        notes.extend_from_slice(&4u32.to_le_bytes());
        notes.extend_from_slice(&3u32.to_le_bytes());
        notes.extend_from_slice(b"GNU\0");
        notes.extend_from_slice(&[0xAB, 0xCD, 0x01, 0x23]);
        assert_eq!(parse_gnu_build_id(&notes).as_deref(), Some(b"abcd0123".as_slice()));

        // Malformed oversized namesz cannot overflow or panic
        let mut bad = Vec::new();
        bad.extend_from_slice(&u32::MAX.to_le_bytes());
        bad.extend_from_slice(&4u32.to_le_bytes());
        bad.extend_from_slice(&3u32.to_le_bytes());
        bad.extend_from_slice(b"GNU\0");
        assert_eq!(parse_gnu_build_id(&bad), None);
    }

    #[test]
    fn maps_anonymous_and_bss_tail_match_enginelayout() {
        assert!(is_anonymous_maps_line(b"01a12000-01bbb000 rw-p 00000000 00:00 0 "));
        assert!(!is_anonymous_maps_line(
            b"5600a000-5600c000 rw-p 00000000 00:00 0                          [heap]"
        ));
        assert!(!is_anonymous_maps_line(
            b"00400000-01a37000 r-xp 00000000 08:02 1234 /games/nwmain-linux"
        ));

        let maps = concat!(
            "00400000-01a00000 r-xp 00000000 08:02 1234 /games/nwmain-linux\n",
            "01a00000-01a12000 rw-p 01600000 08:02 1234 /games/nwmain-linux\n",
            "01a12000-01bbb000 rw-p 00000000 00:00 0 \n",
            "02000000-02100000 rw-p 00000000 00:00 0 \n",
            "5600a000-5600c000 rw-p 00000000 00:00 0                          [heap]\n",
        );
        let r = parse_maps_image_range(maps.as_bytes(), b"/games/nwmain-linux");
        assert_eq!(r, MapsImageRange { lo: 0x0040_0000, hi: 0x01bb_b000 });
    }

    #[test]
    fn pe32_plus_and_rsds_format() {
        let mut img = vec![0u8; 0x800];
        img[0] = b'M';
        img[1] = b'Z';
        img[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        img[0x80..0x84].copy_from_slice(b"PE\0\0");
        img[0x88..0x8C].copy_from_slice(&0x68E4_08BCu32.to_le_bytes());
        let opt = 0x80 + 24;
        img[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
        img[opt + 56..opt + 60].copy_from_slice(&0x800u32.to_le_bytes());
        img[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
        img[opt + 160..opt + 164].copy_from_slice(&0x300u32.to_le_bytes());
        img[opt + 164..opt + 168].copy_from_slice(&28u32.to_le_bytes());

        // Debug directory entry at 0x300 -> Type 2, AddressOfRawData = 0x400
        img[0x30C..0x310].copy_from_slice(&2u32.to_le_bytes());
        img[0x314..0x318].copy_from_slice(&0x400u32.to_le_bytes());

        // RSDS at 0x400 matching 29431F05E0F2461A8BECCFC9E80D8F271
        img[0x400..0x404].copy_from_slice(b"RSDS");
        img[0x404..0x408].copy_from_slice(&0x2943_1F05u32.to_le_bytes());
        img[0x408..0x40A].copy_from_slice(&0xE0F2u16.to_le_bytes());
        img[0x40A..0x40C].copy_from_slice(&0x461Au16.to_le_bytes());
        img[0x40C..0x414].copy_from_slice(&[0x8B, 0xEC, 0xCF, 0xC9, 0xE8, 0x0D, 0x8F, 0x27]);
        img[0x414..0x418].copy_from_slice(&1u32.to_le_bytes());

        let hdr = parse_pe32_plus_header(&img).unwrap();
        assert_eq!(hdr.size_of_image, 0x800);
        assert_eq!(hdr.time_date_stamp, 0x68E4_08BC);
        let key = parse_pe_codeview_rsds(&img, hdr.debug_rva, hdr.debug_size).unwrap();
        assert_eq!(key.as_slice(), b"29431F05E0F2461A8BECCFC9E80D8F271");
    }
}
