//! `cx_materials.2da` for C#: a parsed table lies in Rust until C# gives it back, and is only read from then on, by any thread.

use alloc::boxed::Box;

use cx_core::formats::budget::Budget;
use cx_core::formats::material_rows::Rows;

use crate::bytes_from_raw;

/// Parses the `len` bytes at `data`; null where the machine has no memory for it. `said` gets the rows that count, those left out,
/// the line the first of them is on, and 1 where the file lacks the columns. [`cxrs_material_rows_free`] takes back what it answers.
///
/// # Safety
/// `data` must be valid for `len` bytes and `said` writable for four numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_material_rows_parse(data: *const u8, len: usize, said: *mut [i32; 4]) -> *mut Rows {
    let t = Rows::parse(unsafe { bytes_from_raw(data, len) });
    unsafe { said.write([t.len() as i32, t.dropped as i32, t.first_dropped as i32, t.no_columns as i32]) };
    Budget::endless().boxed(t).map_or(core::ptr::null_mut(), Box::into_raw)
}

/// # Safety
/// `t` must be null or what [`cxrs_material_rows_parse`] answered, given back once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_material_rows_free(t: *mut Rows) {
    if !t.is_null() {
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Where the name of material `k` lies, good for as long as the table is, and its length in `len`; null past the last.
///
/// # Safety
/// `t` must be a table that is not given back while this runs, and `len` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_material_rows_name(t: *const Rows, k: i32, len: *mut i32) -> *const u8 {
    let name = unsafe { t.as_ref() }.and_then(|t| t.material(usize::try_from(k).ok()?));
    unsafe { len.write(name.map_or(0, |n| n.len() as i32)) };
    name.map_or(core::ptr::null(), <[u8]>::as_ptr)
}

/// What the table says of a part: -1 nothing, 0 its own material without the words of glass, else the material's place from 1.
///
/// # Safety
/// `t` must be a table that is not given back while this runs, and each name null or valid for as many UTF-16 units as are said.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_material_rows_find(
    t: *const Rows,
    model: *const u16,
    model_len: i32,
    part: *const u16,
    part_len: i32,
    texture: *const u16,
    texture_len: i32,
) -> i32 {
    let Some(t) = (unsafe { t.as_ref() }) else { return -1 };
    // SAFETY: as the caller promises.
    let name = |at: *const u16, n: i32| match usize::try_from(n) {
        Ok(n) if n > 0 && !at.is_null() => unsafe { core::slice::from_raw_parts(at, n) },
        _ => &[],
    };
    t.find(name(model, model_len), name(part, part_len), name(texture, texture_len)).number()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::{null, null_mut};

    #[test]
    fn a_table_answers_until_it_is_given_back() {
        let file = b"2DA V2.0\n\nModel Part Texture Material\n0 lamp globe **** cx_g\n1 **** a **** cx_h\n2 door **** **** ****\n";
        let wide = |s: &str| s.encode_utf16().collect::<alloc::vec::Vec<u16>>();
        let (lamp, globe, door) = (wide("Lamp"), wide("globe"), wide("door"));
        let mut said = [0; 4];
        let mut len = 0;
        // SAFETY: names as long as is said of them, and a table that is there.
        unsafe {
            let t = cxrs_material_rows_parse(file.as_ptr(), file.len(), &mut said);
            assert_eq!(said, [2, 1, 5, 0]);
            let find = |m: &[u16], p: &[u16]| cxrs_material_rows_find(t, m.as_ptr(), m.len() as i32, p.as_ptr(), p.len() as i32, null(), 0);
            assert_eq!([find(&lamp, &globe), find(&lamp, &lamp), find(&door, &globe)], [1, -1, 0]);
            let at = cxrs_material_rows_name(t, 0, &mut len);
            assert_eq!(core::slice::from_raw_parts(at, len as usize), b"cx_g");
            assert!(cxrs_material_rows_name(t, 1, &mut len).is_null() && cxrs_material_rows_name(t, -1, &mut len).is_null() && len == 0);
            assert_eq!(cxrs_material_rows_find(null(), null(), 0, null(), 0, null(), 0), -1);
            cxrs_material_rows_free(t);
            cxrs_material_rows_free(null_mut());
        }
    }
}
