use alloc::boxed::Box;
use alloc::vec::Vec;
use cx_core::graphics::rhi::handles::HandleTable;
use cx_core::graphics::vk::spirv::{
    loose_block_align, loose_member_span, reflect_block, BlockReflectResult, LooseMemberDesc,
    MemberLayout,
};

use crate::bytes_from_raw;

// ---- HandleTable ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_handle_table_new() -> *mut HandleTable {
    Box::into_raw(Box::new(HandleTable::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_handle_table_free(t: *mut HandleTable) {
    if !t.is_null() {
        unsafe {
            drop(Box::from_raw(t));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_handle_table_add(t: *mut HandleTable) -> u32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).add() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_handle_table_try_get(t: *const HandleTable, h: u32) -> i32 {
    if t.is_null() {
        return -1;
    }
    unsafe { (*t).try_get(h) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_handle_table_remove(t: *mut HandleTable, h: u32) -> i32 {
    if t.is_null() {
        return -1;
    }
    unsafe { (*t).remove(h) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_handle_table_count(t: *const HandleTable) -> i32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).count() as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_handle_table_next(t: *const HandleTable) -> i32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).next_slot() as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_handle_table_live_slots(
    t: *const HandleTable,
    out: *mut u32,
    cap: usize,
) -> usize {
    if t.is_null() || out.is_null() || cap == 0 {
        return 0;
    }
    let buf = unsafe { core::slice::from_raw_parts_mut(out, cap) };
    unsafe { (*t).live_slots(buf) }
}

// ---- VkSpirv ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spirv_reflect_block(
    bytes: *const u8,
    bytes_len: usize,
    storage: u32,
    set: u32,
    binding: u32,
    expected_count: usize,
    out_members: *mut MemberLayout,
    out_res: *mut BlockReflectResult,
) -> u8 {
    let raw = unsafe { bytes_from_raw(bytes, bytes_len) };
    let word_count = raw.len() / 4;
    let mut words = Vec::with_capacity(word_count);
    for chunk in raw.chunks_exact(4) {
        words.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }

    let members_buf: &mut [MemberLayout] = if expected_count == 0 {
        &mut []
    } else if out_members.is_null() {
        let none = BlockReflectResult { found: 0, member_count: 0, block_bytes: 0 };
        if !out_res.is_null() {
            unsafe { *out_res = none; }
        }
        return 0;
    } else {
        unsafe { core::slice::from_raw_parts_mut(out_members, expected_count) }
    };

    let res = reflect_block(&words, storage, set, binding, expected_count, members_buf);
    if !out_res.is_null() {
        unsafe { *out_res = res; }
    }
    res.found
}

// ---- LooseBlock ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_loose_block_align(bytes: i32) -> i32 {
    loose_block_align(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_loose_member_span(
    offset: i32,
    bytes: i32,
    stride: i32,
    ints: u8,
    elem: i32,
    write_bytes: i32,
    block_len: i32,
) -> i32 {
    loose_member_span(
        LooseMemberDesc { offset, bytes, stride, ints },
        elem,
        write_bytes,
        block_len,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::graphics::vk::spirv::{
        DEC_BINDING, DEC_DESCRIPTOR_SET, DEC_OFFSET, OP_DECORATE, OP_MEMBER_DECORATE,
        OP_TYPE_FLOAT, OP_TYPE_POINTER, OP_TYPE_STRUCT, OP_VARIABLE, STORAGE_UNIFORM,
    };

    #[test]
    fn miri_handle_table_roundtrip() {
        unsafe {
            let t = cxrs_handle_table_new();
            let a = cxrs_handle_table_add(t);
            let b = cxrs_handle_table_add(t);
            assert_eq!(cxrs_handle_table_try_get(t, a), 1);
            assert_eq!(cxrs_handle_table_try_get(t, b), 2);
            assert_eq!(cxrs_handle_table_count(t), 2);
            assert_eq!(cxrs_handle_table_remove(t, a), 1);
            assert_eq!(cxrs_handle_table_try_get(t, a), -1);
            let mut live = [0u32; 4];
            assert_eq!(cxrs_handle_table_live_slots(t, live.as_mut_ptr(), 4), 1);
            assert_eq!(live[0], 2);
            cxrs_handle_table_free(t);
            cxrs_handle_table_free(core::ptr::null_mut());
        }
    }

    #[test]
    fn miri_spirv_and_loose_block() {
        let mut words = alloc::vec![0x0723_0203u32, 0x0001_0000, 0, 32, 0];
        let push_inst = |w: &mut Vec<u32>, op: u32, args: &[u32]| {
            w.push((((args.len() + 1) as u32) << 16) | op);
            w.extend_from_slice(args);
        };
        push_inst(&mut words, OP_DECORATE, &[20, DEC_DESCRIPTOR_SET, 0]);
        push_inst(&mut words, OP_DECORATE, &[20, DEC_BINDING, 4]);
        push_inst(&mut words, OP_MEMBER_DECORATE, &[10, 0, DEC_OFFSET, 0]);
        push_inst(&mut words, OP_TYPE_FLOAT, &[2, 32]);
        push_inst(&mut words, OP_TYPE_STRUCT, &[10, 2]);
        push_inst(&mut words, OP_TYPE_POINTER, &[11, STORAGE_UNIFORM, 10]);
        push_inst(&mut words, OP_VARIABLE, &[11, 20, STORAGE_UNIFORM]);

        let mut bytes = Vec::with_capacity(words.len() * 4);
        for w in words {
            bytes.extend_from_slice(&w.to_le_bytes());
        }
        let mut out = [MemberLayout { offset: -1, size: -1 }; 1];
        let mut res = BlockReflectResult { found: 0, member_count: 0, block_bytes: 0 };
        let ok = unsafe {
            cxrs_spirv_reflect_block(
                bytes.as_ptr(),
                bytes.len(),
                STORAGE_UNIFORM,
                0,
                4,
                1,
                out.as_mut_ptr(),
                &mut res,
            )
        };
        assert_eq!(ok, 1);
        assert_eq!(res.block_bytes, 16);
        assert_eq!(out[0], MemberLayout { offset: 0, size: 4 });
        assert_eq!(cxrs_loose_block_align(4), 16);
        assert_eq!(cxrs_loose_member_span(16, 32, 16, 0, 1, 16, 48), 32);
        assert_eq!(cxrs_loose_member_span(16, 32, 16, 0, 2, 16, 48), -1);
    }
}
