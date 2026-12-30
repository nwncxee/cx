//! Verus-verified area settings GFF `VarTable` extractor, knob-group hold expander, and diff logic
//! (`managed/Framework/AreaSettings.cs` and `managed/Services/AreaSettings/AreaSettingsService.cs`).

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use crate::formats::gff::{
    ERR_HEADER_WORD, ERR_NOT_V32, ERR_OK, gff_data_span, gff_list_count, gff_list_item,
    gff_struct, gff_struct_field, gff_text_span, parse_gff_header,
};

const FIELD_TYPE_BYTE: u32 = 0;
const FIELD_TYPE_CHAR: u32 = 1;
const FIELD_TYPE_WORD: u32 = 2;
const FIELD_TYPE_SHORT: u32 = 3;
const FIELD_TYPE_DWORD: u32 = 4;
const FIELD_TYPE_INT: u32 = 5;
const FIELD_TYPE_DWORD64: u32 = 6;
const FIELD_TYPE_INT64: u32 = 7;
const FIELD_TYPE_FLOAT: u32 = 8;
const FIELD_TYPE_DOUBLE: u32 = 9;
const FIELD_TYPE_EXO_STRING: u32 = 10;
const FIELD_TYPE_RESREF: u32 = 11;
const FIELD_TYPE_LIST: u32 = 15;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const CX_PREFIX: &[u8] = b"cx.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldPair {
    pub key: Vec<u8>,
    pub value: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupDial {
    pub key: Vec<u8>,
    pub default_value: Vec<u8>,
    pub persisted: bool,
    pub on_ladder: bool,
    pub is_master: bool,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExHoldPair(HoldPair);

    #[verifier::external_type_specification]
    pub struct ExGroupDial(GroupDial);

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if b'A' <= b && b <= b'Z' { (b + 32) as u8 } else { b }
    }

    pub open spec fn spec_in_byte_list(list: Seq<Vec<u8>>, key: Seq<u8>) -> bool {
        exists|p: int| 0 <= p < list.len() && list[p]@ =~= key
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
))]
const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r@ =~= s@,
))]
fn clone_bytes(s: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    let mut i: usize = 0;
    while i < s.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= s.len(),
                out@.len() == i,
                forall|k: int| 0 <= k < i ==> out@[k] == s@[k],
            ]);
            verus_builtin::decreases(s.len() - i);
        });
        out.push(s[i]);
        i += 1;
    }
    out
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (a@.len() == b@.len() && forall|k: int| 0 <= k < a@.len() ==> a@[k] == b@[k]),
))]
fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < a.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= a.len(),
                a.len() == b.len(),
                forall|k: int| 0 <= k < i ==> a@[k] == b@[k],
            ]);
            verus_builtin::decreases(a.len() - i);
        });
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Strip case-insensitive `"cx."` prefix and ASCII-lowercase the remainder.
/// Requires `name.len() > 3` so bare `"cx."` returns `None`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        name@.len() <= 3 ==> r.is_none(),
        r.is_some() ==> (
            name@.len() > 3
                && r.unwrap()@.len() == name@.len() - 3
                && spec_ascii_lower(name@[0]) == b'c'
                && spec_ascii_lower(name@[1]) == b'x'
                && name@[2] == b'.'
                && (forall|k: int| 0 <= k < r.unwrap()@.len() ==> r.unwrap()@[k] == spec_ascii_lower(r.unwrap()@[k]))
        ),
))]
pub fn strip_cx_prefix(name: &[u8]) -> Option<Vec<u8>> {
    if name.len() <= 3 {
        return None;
    }
    if ascii_lower(name[0]) != b'c' || ascii_lower(name[1]) != b'x' || name[2] != b'.' {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(name.len() - 3);
    let mut i: usize = 3;
    while i < name.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                3 <= i <= name.len(),
                out@.len() == i - 3,
                forall|k: int| 0 <= k < out@.len() ==> out@[k] == spec_ascii_lower(out@[k]),
            ]);
            verus_builtin::decreases(name.len() - i);
        });
        out.push(ascii_lower(name[i]));
        i += 1;
    }
    Some(out)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> exists|k: int| 0 <= k < list@.len() && list@[k].key@ =~= key@,
))]
fn contains_hold_key(list: &[HoldPair], key: &[u8]) -> bool {
    let mut i: usize = 0;
    while i < list.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= list.len(),
                forall|k: int| 0 <= k < i ==> !(list@[k].key@ =~= key@),
            ]);
            verus_builtin::decreases(list.len() - i);
        });
        if bytes_eq(&list[i].key, key) {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_in_byte_list(list@, key@),
))]
fn contains_byte_key(list: &[Vec<u8>], key: &[u8]) -> bool {
    let mut i: usize = 0;
    while i < list.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= list.len(),
                forall|k: int| 0 <= k < i ==> !(list@[k]@ =~= key@),
            ]);
            verus_builtin::decreases(list.len() - i);
        });
        if bytes_eq(&list[i], key) {
            return true;
        }
        i += 1;
    }
    false
}

/// Expand `named` holds with the other persisted dials of each touched holdable group, its master on. A dial on a ladder
/// is a preset's to set and stays the player's; a master is held whatever it ladders on.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r@.len() >= named@.len(),
        forall|k: int| 0 <= k < named@.len() ==> (r@[k].key@ =~= named@[k].key@ && r@[k].value@ =~= named@[k].value@),
))]
pub fn expand_holds(named: &[HoldPair], extra_dials: &[GroupDial]) -> Vec<HoldPair> {
    let mut out: Vec<HoldPair> = Vec::with_capacity(named.len());
    let mut i: usize = 0;
    while i < named.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= named.len(),
                out@.len() == i,
                forall|k: int| 0 <= k < i ==> (out@[k].key@ =~= named@[k].key@ && out@[k].value@ =~= named@[k].value@),
            ]);
            verus_builtin::decreases(named.len() - i);
        });
        out.push(HoldPair {
            key: clone_bytes(&named[i].key),
            value: clone_bytes(&named[i].value),
        });
        i += 1;
    }
    let mut j: usize = 0;
    while j < extra_dials.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= extra_dials.len(),
                out@.len() >= named@.len(),
                forall|k: int| 0 <= k < named@.len() ==> (out@[k].key@ =~= named@[k].key@ && out@[k].value@ =~= named@[k].value@),
            ]);
            verus_builtin::decreases(extra_dials.len() - j);
        });
        let d = &extra_dials[j];
        if d.persisted && (d.is_master || !d.on_ladder) && !contains_hold_key(named, &d.key) && !contains_hold_key(&out, &d.key) {
            let val = if d.is_master {
                let one = [b'1'];
                clone_bytes(&one)
            } else {
                clone_bytes(&d.default_value)
            };
            out.push(HoldPair {
                key: clone_bytes(&d.key),
                value: val,
            });
        }
        j += 1;
    }
    out
}

/// Compute keys in `prev_held` that are not in `new_keys` so exiting areas cleanly release stale holds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        forall|k: int| 0 <= k < r@.len() ==>
            spec_in_byte_list(prev_held@, #[trigger] r@[k]@)
            && !spec_in_byte_list(new_keys@, r@[k]@),
))]
pub fn diff_area_holds(prev_held: &[Vec<u8>], new_keys: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut to_release: Vec<Vec<u8>> = Vec::new();
    let mut i: usize = 0;
    while i < prev_held.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= prev_held.len(),
                forall|k: int| 0 <= k < to_release@.len() ==>
                    spec_in_byte_list(prev_held@, #[trigger] to_release@[k]@)
                    && !spec_in_byte_list(new_keys@, to_release@[k]@),
            ]);
            verus_builtin::decreases(prev_held.len() - i);
        });
        if !contains_byte_key(new_keys, &prev_held[i]) {
            let item = clone_bytes(&prev_held[i]);
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(prev_held@[i as int]@ =~= item@);
            }
            to_release.push(item);
        }
        i += 1;
    }
    to_release
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn fixed_label(raw: &[u8], off: i32) -> &[u8] {
    let at = off.max(0) as usize;
    let end = (at + 16).min(raw.len());
    let slice = &raw[at..end];
    match slice.iter().position(|&b| b == 0) {
        Some(n) => &slice[..n],
        None => slice,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn field_as_value(
    raw: &[u8],
    hdr: &crate::formats::gff::GffHeader,
    field_type: u32,
    data_or_off: u32,
) -> Result<Option<Vec<u8>>, String> {
    use alloc::format;
    match field_type {
        FIELD_TYPE_BYTE => Ok(Some(format!("{}", data_or_off as u8).into_bytes())),
        FIELD_TYPE_CHAR => Ok(Some(format!("{}", data_or_off as u8 as i8).into_bytes())),
        FIELD_TYPE_WORD => Ok(Some(format!("{}", data_or_off as u16).into_bytes())),
        FIELD_TYPE_SHORT => Ok(Some(format!("{}", data_or_off as u16 as i16).into_bytes())),
        FIELD_TYPE_DWORD => Ok(Some(format!("{}", data_or_off).into_bytes())),
        FIELD_TYPE_INT => Ok(Some(format!("{}", data_or_off as i32).into_bytes())),
        FIELD_TYPE_DWORD64 | FIELD_TYPE_INT64 => {
            let sp = gff_data_span(hdr, raw.len(), data_or_off, 8);
            if sp.ok == 0 {
                return Err(String::from("field data past its block"));
            }
            let b: [u8; 8] = raw[sp.at as usize..sp.at as usize + 8]
                .try_into()
                .map_err(|_| String::from("field data past its block"))?;
            Ok(Some(format!("{}", i64::from_le_bytes(b)).into_bytes()))
        }
        FIELD_TYPE_FLOAT => {
            let v = f32::from_bits(data_or_off);
            Ok(Some(format!("{v}").into_bytes()))
        }
        FIELD_TYPE_DOUBLE => {
            let sp = gff_data_span(hdr, raw.len(), data_or_off, 8);
            if sp.ok == 0 {
                return Err(String::from("field data past its block"));
            }
            let b: [u8; 8] = raw[sp.at as usize..sp.at as usize + 8]
                .try_into()
                .map_err(|_| String::from("field data past its block"))?;
            let v = f64::from_le_bytes(b) as f32;
            Ok(Some(format!("{v}").into_bytes()))
        }
        FIELD_TYPE_EXO_STRING | FIELD_TYPE_RESREF => {
            let is_resref = field_type == FIELD_TYPE_RESREF;
            let sp = gff_text_span(raw, hdr, data_or_off, is_resref);
            if sp.ok == 0 {
                if !is_resref && sp.raw_len > i32::MAX as u32 {
                    return Err(format!("string of {} bytes", sp.raw_len));
                }
                return Err(String::from("field data past its block"));
            }
            Ok(Some(raw[sp.at as usize..sp.at as usize + sp.len as usize].to_vec()))
        }
        _ => Ok(None),
    }
}

/// Hard caps on untrusted `.git` VarTable decoding so hostile/corrupt GFFs cannot stall the game thread.
pub const MAX_GIT_BYTES: usize = 16 * 1024 * 1024;
const MAX_TOP_FIELDS: u32 = 4096;
const MAX_VARTABLE_ITEMS: u32 = 8192;
const MAX_ITEM_FIELDS: u32 = 64;
const MAX_OUTPUT_BYTES: usize = 512 * 1024;

/// Extract every `cx.<knob>` variable pair in a GFF `.git`'s top-level `VarTable`, in file order.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn read_git_vars(raw: &[u8]) -> Result<Vec<HoldPair>, String> {
    use alloc::format;
    if raw.len() > MAX_GIT_BYTES {
        return Err(format!("GFF size {} exceeds {} byte ceiling", raw.len(), MAX_GIT_BYTES));
    }
    let hdr = parse_gff_header(raw);
    if hdr.err != ERR_OK {
        return Err(match hdr.err {
            ERR_NOT_V32 => String::from("not a GFF V3.2 file"),
            ERR_HEADER_WORD => format!("header word at {} is {}", hdr.err_field, hdr.err_val),
            _ => format!("block {}+{} past the file", hdr.err_val, hdr.err_len),
        });
    }
    let top_st = gff_struct(raw, &hdr, 0);
    if top_st.ok == 0 {
        return Err(format!("struct 0 past {}", hdr.struct_count));
    }
    let top_limit = top_st.field_count.min(MAX_TOP_FIELDS);
    let mut vt_loc: Option<(u32, u32)> = None;
    for k in 0..top_limit {
        let fi = gff_struct_field(raw, &hdr, top_st.data_or_offset, top_st.field_count, k);
        if fi.ok == 0 {
            return Err(match fi.err_code {
                1 => format!("field {} past {}", fi.bad_index, hdr.field_count),
                2 => format!("label {} past {}", fi.bad_index, hdr.label_count),
                _ => String::from("field index past its block"),
            });
        }
        if fixed_label(raw, fi.label_off) == b"VarTable" {
            vt_loc = Some((fi.field_type, fi.data_or_offset));
            break;
        }
    }
    let Some((vt_type, vt_data)) = vt_loc else {
        return Ok(Vec::new());
    };
    if vt_type != FIELD_TYPE_LIST {
        return Ok(Vec::new());
    }
    let li = gff_list_count(raw, &hdr, vt_data);
    if li.ok == 0 {
        return Err(String::from("list index past its block"));
    }
    if li.count > MAX_VARTABLE_ITEMS {
        return Err(format!("VarTable has {} items (ceiling {MAX_VARTABLE_ITEMS})", li.count));
    }
    let mut out = Vec::new();
    let mut total_bytes: usize = 0;
    for k in 0..li.count {
        let item = gff_list_item(raw, &hdr, vt_data, k);
        if item.ok == 0 {
            return Err(if item.err_code == 2 {
                format!("struct {} past {}", item.struct_index, hdr.struct_count)
            } else {
                String::from("list index past its block")
            });
        }
        let st = gff_struct(raw, &hdr, item.struct_index);
        if st.ok == 0 {
            return Err(format!("struct {} past {}", item.struct_index, hdr.struct_count));
        }
        if st.field_count > MAX_ITEM_FIELDS {
            return Err(format!(
                "VarTable entry struct {} has {} fields (ceiling {MAX_ITEM_FIELDS})",
                item.struct_index, st.field_count
            ));
        }
        let mut var_name: Option<Vec<u8>> = None;
        let mut val_field: Option<(u32, u32)> = None;
        for f_idx in 0..st.field_count {
            let fi = gff_struct_field(raw, &hdr, st.data_or_offset, st.field_count, f_idx);
            if fi.ok == 0 {
                return Err(match fi.err_code {
                    1 => format!("field {} past {}", fi.bad_index, hdr.field_count),
                    2 => format!("label {} past {}", fi.bad_index, hdr.label_count),
                    _ => String::from("field index past its block"),
                });
            }
            let lbl = fixed_label(raw, fi.label_off);
            if lbl == b"Name" && var_name.is_none() {
                if fi.field_type == FIELD_TYPE_EXO_STRING || fi.field_type == FIELD_TYPE_RESREF {
                    var_name = field_as_value(raw, &hdr, fi.field_type, fi.data_or_offset)?;
                }
            } else if lbl == b"Value" && val_field.is_none() {
                val_field = Some((fi.field_type, fi.data_or_offset));
            }
            if var_name.is_some() && val_field.is_some() {
                break;
            }
        }
        let Some(raw_name) = var_name else { continue };
        let Some(key) = strip_cx_prefix(&raw_name) else { continue };
        let Some((ft, doff)) = val_field else { continue };
        if let Some(val) = field_as_value(raw, &hdr, ft, doff)? {
            total_bytes = total_bytes.saturating_add(key.len()).saturating_add(val.len());
            if total_bytes > MAX_OUTPUT_BYTES {
                return Err(format!("VarTable output exceeds {MAX_OUTPUT_BYTES} byte ceiling"));
            }
            out.push(HoldPair { key, value: val });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode_b64(src: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut buf: u32 = 0;
        let mut bits: u32 = 0;
        for &c in src {
            let v = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' => continue,
                _ => continue,
            };
            buf = (buf << 6) | (v as u32);
            bits += 6;
            if bits >= 8 {
                bits -= 8;
                out.push((buf >> bits) as u8);
            }
        }
        out
    }

    #[test]
    fn area_settings_fixture_and_holds_match_selfcheck() {
        let fixture = decode_b64(
            b"R0lUIFYzLjI4AAAABwAAAIwAAAATAAAAcAEAAAcAAADgAQAAXAAAADwCAABIAAAAhAIAABwAAAD/////PAAAAAMAAAD/////AAAAAAEAAAAAAAAAAAAAAAMAAAAAAAAADAAAAAMAAAAAAAAAGAAAAAMAAAAAAAAAJAAAAAMAAAAAAAAAMAAAAAMAAAAFAAAAAQAAAAcAAAAOAAAAAAAAAAEAAAAPAAAAAgAAAAAAAAAKAAAABAAAAAAAAAAEAAAABQAAAAIAAAAIAAAABgAAAJqZmT4KAAAABAAAABAAAAAEAAAABQAAAAEAAAAFAAAABgAAAAUAAAAKAAAABAAAAB8AAAAEAAAABQAAAAEAAAAFAAAABgAAAAEAAAAKAAAABAAAADIAAAAEAAAABQAAAAMAAAAKAAAABgAAAEUAAAAKAAAABAAAAE0AAAAEAAAABQAAAAIAAAAIAAAABgAAAAAAIsIPAAAAAwAAAAQAAABBcmVhUHJvcGVydGllcwAATXVzaWNEYXkAAAAAAAAAAENyZWF0dXJlIExpc3QAAABWYXJUYWJsZQAAAAAAAAAATmFtZQAAAAAAAAAAAAAAAFR5cGUAAAAAAAAAAAAAAABWYWx1ZQAAAAAAAAAAAAAADAAAAGN4LnZmb2cuaGF6ZQsAAABxdWVzdF9zdGF0ZQ8AAABjeC52Zm9nLmVuYWJsZWQPAAAAQ1gudmZvZy5xdWFsaXR5BAAAAGhpZ2gLAAAAY3gudmZvZy50b3ADAAAABAAAAAUAAAAGAAAABwAAAAgAAAAJAAAACgAAAAsAAAAMAAAADQAAAA4AAAAPAAAAEAAAABEAAAABAAAAAgAAABIAAAAAAAAABQAAAAIAAAADAAAABAAAAAUAAAAGAAAA",
        );
        let vars = read_git_vars(&fixture).unwrap();
        let joined: Vec<String> = vars
            .iter()
            .map(|p| {
                alloc::format!(
                    "{}={}",
                    core::str::from_utf8(&p.key).unwrap(),
                    core::str::from_utf8(&p.value).unwrap()
                )
            })
            .collect();
        assert_eq!(
            joined.join(";"),
            "vfog.haze=0.3;vfog.enabled=1;vfog.quality=high;vfog.top=-40.5"
        );
        assert!(read_git_vars(&[1, 2, 3]).is_err());
        assert!(read_git_vars(&fixture[..300]).is_err());

        let named = [
            HoldPair { key: b"cx-area-selfcheck.named".to_vec(), value: b"0.7".to_vec() },
            HoldPair { key: b"other.x".to_vec(), value: b"1".to_vec() },
        ];
        let dials = [
            GroupDial { key: b"cx-area-selfcheck.enabled".to_vec(), default_value: b"0".to_vec(), persisted: true, on_ladder: false, is_master: true },
            GroupDial { key: b"cx-area-selfcheck.dial".to_vec(), default_value: b"0.25".to_vec(), persisted: true, on_ladder: false, is_master: false },
            GroupDial { key: b"cx-area-selfcheck.named".to_vec(), default_value: b"0.5".to_vec(), persisted: true, on_ladder: false, is_master: false },
            GroupDial { key: b"cx-area-selfcheck.preset".to_vec(), default_value: b"a".to_vec(), persisted: true, on_ladder: false, is_master: false },
            GroupDial { key: b"cx-area-selfcheck.rung".to_vec(), default_value: b"0.5".to_vec(), persisted: true, on_ladder: true, is_master: false },
            GroupDial { key: b"cx-area-laddered.enabled".to_vec(), default_value: b"0".to_vec(), persisted: true, on_ladder: true, is_master: true },
        ];
        let expanded = expand_holds(&named, &dials);
        let exp_str: Vec<String> = expanded
            .iter()
            .map(|p| alloc::format!("{}={}", core::str::from_utf8(&p.key).unwrap(), core::str::from_utf8(&p.value).unwrap()))
            .collect();
        assert_eq!(
            exp_str.join(";"),
            "cx-area-selfcheck.named=0.7;other.x=1;cx-area-selfcheck.enabled=1;cx-area-selfcheck.dial=0.25;cx-area-selfcheck.preset=a;cx-area-laddered.enabled=1"
        );
        let rel = diff_area_holds(&[b"a".to_vec(), b"b".to_vec()], &[b"b".to_vec(), b"c".to_vec()]);
        assert_eq!(rel, alloc::vec![b"a".to_vec()]);
    }

    #[test]
    fn read_git_vars_rejects_oversized_input() {
        let huge = alloc::vec![0u8; MAX_GIT_BYTES + 1];
        assert!(read_git_vars(&huge).is_err());
    }
}
