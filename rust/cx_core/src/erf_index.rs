//! Minimal zero-allocation-heavy ERF/HAK V1.0 / E1.0 reader (`no_std + alloc`) and
//! authoritative NWN:EE resource-type / extension table.
//!
//! Used by the Mod & Asset Manager to index `.hak` / `.erf` archives for overlap
//! detection and 2DA warnings using just two tiny header + key-list reads.

use alloc::string::String;
use alloc::vec::Vec;

/// Size of the fixed BioWare ERF/HAK header in bytes.
pub const ERF_HEADER_SIZE: usize = 160;
/// Size of one entry in a V1.0 ERF/HAK key list in bytes (`16B ResRef + 4B ResID + 2B ResType + 2B Unused`).
pub const ERF_KEY_ENTRY_SIZE: usize = 24;
/// Size of one entry in an extended NWN:EE E1.0 ERF/HAK key list (`24B V1.0 key + 20B SHA-1`).
pub const ERF_E10_KEY_ENTRY_SIZE: usize = 44;
/// Defensive upper bound on ERF/HAK entry count to avoid runaway allocations on corrupt files.
pub const MAX_ERF_ENTRIES: u32 = 262_144;

/// Parsed 160-byte ERF/HAK V1.0 / E1.0 file header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ErfHeader {
    pub file_type: [u8; 4],
    pub key_entry_size: usize,
    pub entry_count: u32,
    pub offset_to_key_list: u32,
    pub offset_to_resource_list: u32,
}

/// One resource entry from an ERF/HAK key list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErfKeyEntry {
    pub resref_lower: String,
    pub res_id: u32,
    pub res_type: u16,
}

/// Authoritative mapping of all 92 Beamdog NWN:EE resource types (`CExoBaseInternal::CreateResourceExtensionTable`).
pub const RESTYPE_TABLE: &[(u16, &str)] = &[
    (0, "res"),
    (1, "bmp"),
    (2, "mve"),
    (3, "tga"),
    (4, "wav"),
    (6, "plt"),
    (7, "ini"),
    (8, "bmu"),
    (9, "mpg"),
    (10, "txt"),
    (2000, "plh"),
    (2001, "tex"),
    (2002, "mdl"),
    (2003, "thg"),
    (2005, "fnt"),
    (2007, "lua"),
    (2008, "slt"),
    (2009, "nss"),
    (2010, "ncs"),
    (2011, "mod"),
    (2012, "are"),
    (2013, "set"),
    (2014, "ifo"),
    (2015, "bic"),
    (2016, "wok"),
    (2017, "2da"),
    (2018, "tlk"),
    (2022, "txi"),
    (2023, "git"),
    (2024, "bti"),
    (2025, "uti"),
    (2026, "btc"),
    (2027, "utc"),
    (2029, "dlg"),
    (2030, "itp"),
    (2031, "btt"),
    (2032, "utt"),
    (2033, "dds"),
    (2034, "bts"),
    (2035, "uts"),
    (2036, "ltr"),
    (2037, "gff"),
    (2038, "fac"),
    (2039, "bte"),
    (2040, "ute"),
    (2041, "btd"),
    (2042, "utd"),
    (2043, "btp"),
    (2044, "utp"),
    (2045, "dft"),
    (2046, "gic"),
    (2047, "gui"),
    (2048, "css"),
    (2049, "ccs"),
    (2050, "btm"),
    (2051, "utm"),
    (2052, "dwk"),
    (2053, "pwk"),
    (2054, "btg"),
    (2055, "utg"),
    (2056, "jrl"),
    (2057, "sav"),
    (2058, "utw"),
    (2059, "4pc"),
    (2060, "ssf"),
    (2061, "hak"),
    (2062, "nwm"),
    (2063, "bik"),
    (2064, "ndb"),
    (2065, "ptm"),
    (2066, "ptt"),
    (2067, "bak"),
    (2068, "dat"),
    (2069, "shd"),
    (2070, "xbc"),
    (2071, "wbm"),
    (2072, "mtr"),
    (2073, "ktx"),
    (2074, "ttf"),
    (2075, "sql"),
    (2076, "tml"),
    (2077, "sq3"),
    (2078, "lod"),
    (2079, "gif"),
    (2080, "png"),
    (2081, "jpg"),
    (2082, "caf"),
    (2083, "jui"),
    (2084, "cdb"),
    (9997, "erf"),
    (9998, "bif"),
    (9999, "key"),
];

/// Map a numeric NWN:EE resource type ID to its lowercase file extension (without dot).
pub fn restype_to_ext(res_type: u16) -> Option<&'static str> {
    for &(id, ext) in RESTYPE_TABLE {
        if id == res_type {
            return Some(ext);
        }
    }
    None
}

/// Map a file extension (case-insensitive, with or without leading dot) to its numeric NWN:EE resource type ID.
pub fn ext_to_restype(ext: &str) -> Option<u16> {
    let trimmed = ext.trim().strip_prefix('.').unwrap_or(ext.trim());
    for &(id, table_ext) in RESTYPE_TABLE {
        if trimmed.eq_ignore_ascii_case(table_ext) {
            return Some(id);
        }
    }
    None
}

fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn read_u16_le(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

/// Parse the 160-byte ERF/HAK V1.0 or extended E1.0 header. Returns `None` on bad magic/version or corrupt offsets/counts.
pub fn parse_erf_header(bytes: &[u8]) -> Option<ErfHeader> {
    if bytes.len() < ERF_HEADER_SIZE {
        return None;
    }
    let file_type = [bytes[0], bytes[1], bytes[2], bytes[3]];
    if !matches!(&file_type, b"HAK " | b"ERF " | b"MOD " | b"SAV ") {
        return None;
    }
    let (key_entry_size, res_entry_size) = match &bytes[4..8] {
        b"V1.0" => (ERF_KEY_ENTRY_SIZE, 8u32),
        b"E1.0" => (ERF_E10_KEY_ENTRY_SIZE, 16u32),
        _ => return None,
    };
    let entry_count = read_u32_le(bytes, 16);
    if entry_count > MAX_ERF_ENTRIES {
        return None;
    }
    let offset_to_key_list = read_u32_le(bytes, 24);
    let offset_to_resource_list = read_u32_le(bytes, 28);
    if entry_count > 0 {
        let min_off = ERF_HEADER_SIZE as u32;
        if offset_to_key_list < min_off || offset_to_resource_list < min_off {
            return None;
        }
        let key_bytes = entry_count.checked_mul(key_entry_size as u32)?;
        offset_to_key_list.checked_add(key_bytes)?;
        let res_bytes = entry_count.checked_mul(res_entry_size)?;
        offset_to_resource_list.checked_add(res_bytes)?;
    }
    Some(ErfHeader {
        file_type,
        key_entry_size,
        entry_count,
        offset_to_key_list,
        offset_to_resource_list,
    })
}

/// Parse up to `entry_count` 24-byte V1.0 entries from the raw key-list slice.
pub fn parse_erf_key_list(bytes: &[u8], entry_count: u32) -> Vec<ErfKeyEntry> {
    parse_erf_key_list_with_stride(bytes, entry_count, ERF_KEY_ENTRY_SIZE)
}

/// Parse up to `entry_count` key entries using the given entry stride (`24` for V1.0, `44` for E1.0).
pub fn parse_erf_key_list_with_stride(
    bytes: &[u8],
    entry_count: u32,
    entry_size: usize,
) -> Vec<ErfKeyEntry> {
    if entry_size < ERF_KEY_ENTRY_SIZE {
        return Vec::new();
    }
    let capped = entry_count.min(MAX_ERF_ENTRIES) as usize;
    let available = bytes.len() / entry_size;
    let count = capped.min(available);
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = i * entry_size;
        let raw_ref = &bytes[off..off + 16];
        let mut end = raw_ref.iter().position(|&c| c == 0).unwrap_or(16);
        while end > 0 && raw_ref[end - 1] == b' ' {
            end -= 1;
        }
        let mut start = 0usize;
        while start < end && raw_ref[start] == b' ' {
            start += 1;
        }
        if start >= end {
            continue;
        }
        let slice = &raw_ref[start..end];
        if slice
            .iter()
            .any(|&ch| ch < 0x20 || ch >= 0x7F || matches!(ch, b'/' | b'\\' | b'|'))
        {
            continue;
        }
        let mut resref_lower = String::with_capacity(slice.len());
        for &ch in slice {
            resref_lower.push((ch as char).to_ascii_lowercase());
        }
        let res_id = read_u32_le(bytes, off + 16);
        let res_type = read_u16_le(bytes, off + 20);
        out.push(ErfKeyEntry {
            resref_lower,
            res_id,
            res_type,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn make_synthetic_hak(entries: &[(&str, u32, u16)]) -> Vec<u8> {
        let key_off = ERF_HEADER_SIZE as u32;
        let res_off = key_off + (entries.len() * ERF_KEY_ENTRY_SIZE) as u32;
        let mut buf = vec![0u8; res_off as usize];
        buf[0..4].copy_from_slice(b"HAK ");
        buf[4..8].copy_from_slice(b"V1.0");
        buf[16..20].copy_from_slice(&(entries.len() as u32).to_le_bytes());
        buf[24..28].copy_from_slice(&key_off.to_le_bytes());
        buf[28..32].copy_from_slice(&res_off.to_le_bytes());
        for (i, (name, id, rt)) in entries.iter().enumerate() {
            let off = key_off as usize + i * ERF_KEY_ENTRY_SIZE;
            let nb = name.as_bytes();
            let copy_n = nb.len().min(16);
            buf[off..off + copy_n].copy_from_slice(&nb[..copy_n]);
            buf[off + 16..off + 20].copy_from_slice(&id.to_le_bytes());
            buf[off + 20..off + 22].copy_from_slice(&rt.to_le_bytes());
        }
        buf
    }

    #[test]
    fn restype_table_roundtrips_all_92_entries() {
        assert_eq!(RESTYPE_TABLE.len(), 92);
        for &(id, ext) in RESTYPE_TABLE {
            assert_eq!(restype_to_ext(id), Some(ext));
            assert_eq!(ext_to_restype(ext), Some(id));
            assert_eq!(ext_to_restype(&format!(".{}", ext.to_ascii_uppercase())), Some(id));
        }
        assert_eq!(ext_to_restype("2da"), Some(2017));
        assert_eq!(ext_to_restype("shd"), Some(2069));
        assert_eq!(ext_to_restype("mtr"), Some(2072));
        assert_eq!(ext_to_restype("hak"), Some(2061));
        assert_eq!(ext_to_restype("erf"), Some(9997));
    }

    #[test]
    fn parses_valid_hak_and_rejects_corrupt() {
        let data = make_synthetic_hak(&[("Appearance", 0, 2017), ("c_drider", 1, 2002)]);
        let hdr = parse_erf_header(&data).expect("valid header");
        assert_eq!(&hdr.file_type, b"HAK ");
        assert_eq!(hdr.entry_count, 2);
        let keys = parse_erf_key_list(&data[hdr.offset_to_key_list as usize..], hdr.entry_count);
        assert_eq!(keys.len(), 2);
        assert_eq!(keys[0].resref_lower, "appearance");
        assert_eq!(keys[0].res_type, 2017);
        assert_eq!(keys[1].resref_lower, "c_drider");
        assert_eq!(keys[1].res_type, 2002);

        // Corrupt magic
        let mut bad = data.clone();
        bad[0] = b'X';
        assert_eq!(parse_erf_header(&bad), None);

        // Excessive entry count > MAX_ERF_ENTRIES
        let mut huge = data.clone();
        huge[16..20].copy_from_slice(&(MAX_ERF_ENTRIES + 1).to_le_bytes());
        assert_eq!(parse_erf_header(&huge), None);

        // Overflowing offset_to_key_list / offset_to_resource_list or < ERF_HEADER_SIZE
        let mut bad_key_ovf = data.clone();
        bad_key_ovf[24..28].copy_from_slice(&(u32::MAX - 4).to_le_bytes());
        assert_eq!(parse_erf_header(&bad_key_ovf), None);

        let mut bad_res_ovf = data.clone();
        bad_res_ovf[28..32].copy_from_slice(&(u32::MAX - 4).to_le_bytes());
        assert_eq!(parse_erf_header(&bad_res_ovf), None);

        let mut bad_res_low = data.clone();
        bad_res_low[28..32].copy_from_slice(&100u32.to_le_bytes());
        assert_eq!(parse_erf_header(&bad_res_low), None);

        // Malformed ResRef entries (non-ASCII, path sep, pipe, control) are skipped safely
        let mut raw_list = vec![0u8; ERF_KEY_ENTRY_SIZE * 5];
        raw_list[..16].copy_from_slice(b"good_res\0\0\0\0\0\0\0\0");
        raw_list[20..22].copy_from_slice(&2002u16.to_le_bytes());
        raw_list[ERF_KEY_ENTRY_SIZE..ERF_KEY_ENTRY_SIZE + 16].copy_from_slice(b"bad|pipe\0\0\0\0\0\0\0\0");
        raw_list[ERF_KEY_ENTRY_SIZE * 2..ERF_KEY_ENTRY_SIZE * 2 + 16].copy_from_slice(b"bad/slash\0\0\0\0\0\0\0");
        raw_list[ERF_KEY_ENTRY_SIZE * 3..ERF_KEY_ENTRY_SIZE * 3 + 16].copy_from_slice(b"bad\nctrl\0\0\0\0\0\0\0\0");
        raw_list[ERF_KEY_ENTRY_SIZE * 4..ERF_KEY_ENTRY_SIZE * 4 + 16].copy_from_slice(b"\x80\xfflatin1\0\0\0\0\0\0\0\0");
        let parsed = parse_erf_key_list(&raw_list, 5);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].resref_lower, "good_res");

        // E1.0 44-byte key stride + trailing/all-space ResRef rejection
        let key_off = ERF_HEADER_SIZE;
        let res_off = key_off + 3 * ERF_E10_KEY_ENTRY_SIZE;
        let mut e10 = vec![0u8; res_off];
        e10[0..4].copy_from_slice(b"HAK ");
        e10[4..8].copy_from_slice(b"E1.0");
        e10[16..20].copy_from_slice(&3u32.to_le_bytes());
        e10[24..28].copy_from_slice(&(key_off as u32).to_le_bytes());
        e10[28..32].copy_from_slice(&(res_off as u32).to_le_bytes());
        e10[key_off..key_off + 7].copy_from_slice(b"first  ");
        e10[key_off + 16..key_off + 20].copy_from_slice(&0u32.to_le_bytes());
        e10[key_off + 20..key_off + 22].copy_from_slice(&2069u16.to_le_bytes());
        let off1 = key_off + ERF_E10_KEY_ENTRY_SIZE;
        e10[off1..off1 + 16].copy_from_slice(b"                ");
        e10[off1 + 20..off1 + 22].copy_from_slice(&2069u16.to_le_bytes());
        let off2 = key_off + ERF_E10_KEY_ENTRY_SIZE * 2;
        e10[off2..off2 + 6].copy_from_slice(b"second");
        e10[off2 + 16..off2 + 20].copy_from_slice(&1u32.to_le_bytes());
        e10[off2 + 20..off2 + 22].copy_from_slice(&2072u16.to_le_bytes());

        let hdr_e10 = parse_erf_header(&e10).expect("valid E1.0 header");
        assert_eq!(hdr_e10.key_entry_size, ERF_E10_KEY_ENTRY_SIZE);
        let keys_e10 = parse_erf_key_list_with_stride(
            &e10[hdr_e10.offset_to_key_list as usize..],
            hdr_e10.entry_count,
            hdr_e10.key_entry_size,
        );
        assert_eq!(keys_e10.len(), 2);
        assert_eq!(keys_e10[0].resref_lower, "first");
        assert_eq!(keys_e10[0].res_type, 2069);
        assert_eq!(keys_e10[1].resref_lower, "second");
        assert_eq!(keys_e10[1].res_type, 2072);

        // E1.0 resource entry size is 16 bytes; detect resource-table offset overflow at 16B stride
        // even when 8B stride (V1.0) fits inside u32::MAX.
        let mut e10_ov = [0u8; ERF_HEADER_SIZE];
        e10_ov[0..8].copy_from_slice(b"HAK E1.0");
        e10_ov[16..20].copy_from_slice(&2u32.to_le_bytes());
        e10_ov[24..28].copy_from_slice(&160u32.to_le_bytes());
        e10_ov[28..32].copy_from_slice(&(u32::MAX - 20).to_le_bytes());
        assert!(parse_erf_header(&e10_ov).is_none());

        let mut v10_ok = e10_ov;
        v10_ok[4..8].copy_from_slice(b"V1.0");
        assert!(parse_erf_header(&v10_ok).is_some());

        // Leading and trailing ASCII spaces in raw ResRefs are trimmed.
        let padded = make_synthetic_hak(&[("  LeadTrim  ", 42, 2002)]);
        let padded_hdr = parse_erf_header(&padded).expect("valid padded hak");
        let padded_keys = parse_erf_key_list(&padded[padded_hdr.offset_to_key_list as usize..], 1);
        assert_eq!(padded_keys.len(), 1);
        assert_eq!(padded_keys[0].resref_lower, "leadtrim");
    }
}
