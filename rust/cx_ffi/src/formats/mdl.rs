//! The model parser for C#: one call, one block of bytes back, which the caller frees once. The parse runs on the
//! calling thread and asks its questions there.

use core::ffi::c_void;

use alloc::vec::Vec;
use cx_core::formats::budget::Budget;
use cx_core::formats::mdl::tangents::{tangents, Source};
use cx_core::formats::mdl::{budget, pack, parse, Host, Model, Stop, Tally};
use cx_core::formats::mdl_binary::engine_controller_id;

use cx_host::services::alloy::{model_blocks::{self as blocks, Block}, model_workers as workers};

use crate::bytes_from_raw;

/// Takes the materials the nodes name: `len` bytes, each name behind its length as a `u32`. 0 to go on.
pub type NamedFn = unsafe extern "C" fn(ctx: *mut c_void, names: *const u8, len: usize) -> i32;
/// Writes the render hint a material states. 0 to go on.
pub type HintFn = unsafe extern "C" fn(ctx: *mut c_void, name: *const u8, len: usize, hint: *mut i32) -> i32;

struct Caller {
    ctx: *mut c_void,
    named: Option<NamedFn>,
    hint: Option<HintFn>,
}

fn go_on(answer: i32) -> Result<(), Stop> {
    if answer == 0 { Ok(()) } else { Err(Stop::Host) }
}

impl Host for Caller {
    fn named(&mut self, model: &Model, b: &Budget) -> Result<(), Stop> {
        let Some(named) = self.named else { return Ok(()) };
        let mut names = Vec::new();
        for name in model.materials(b)? {
            b.append(&mut names, &(name.len() as u32).to_le_bytes())?;
            b.append(&mut names, name)?;
        }
        go_on(unsafe { named(self.ctx, names.as_ptr(), names.len()) })
    }

    fn hint(&mut self, material: &[u8]) -> Result<i32, Stop> {
        let mut answer = 0;
        if let Some(hint) = self.hint {
            go_on(unsafe { hint(self.ctx, material.as_ptr(), material.len(), &mut answer) })?;
        }
        Ok(answer)
    }
}

/// Hands `block` out.
///
/// # Safety
/// `out_len` must be writable.
unsafe fn give(block: Vec<u8>, out_len: *mut usize) -> *mut u8 {
    let (at, len) = Block::hand_out(block);
    unsafe { out_len.write(len) };
    at
}

/// Parses the `len` bytes of a model file at `data` into a block of `*out_len` bytes (`cx_core::formats::mdl::pack`), the
/// model or the reason there is none, which the caller gives back to [`cxrs_mdl_block_free`].
///
/// # Safety
/// `data` must be valid for `len` bytes and `out_len` writable; `named` and `hint` must take `ctx` and not unwind.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_parse(
    data: *const u8,
    len: usize,
    named: Option<NamedFn>,
    hint: Option<HintFn>,
    ctx: *mut c_void,
    out_len: *mut usize,
) -> *mut u8 {
    let b = budget(len);
    let (model, tally) = parse(unsafe { bytes_from_raw(data, len) }, &mut Caller { ctx, named, hint }, &b);
    unsafe { give(pack::pack(model, tally, &b), out_len) }
}

/// The tangents of a mesh as a block, for one whose material came late.
///
/// # Safety
/// Each pointer must be valid for its count of elements and `out_len` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_tangents(
    positions: *const [f32; 3],
    position_count: usize,
    normals: *const [f32; 3],
    normal_count: usize,
    uv: *const [f32; 2],
    uv_count: usize,
    indices: *const u32,
    index_count: usize,
    one_side: u8,
    out_len: *mut usize,
) -> *mut u8 {
    let source = unsafe {
        Source {
            positions: many(positions, position_count),
            normals: many(normals, normal_count),
            uv: many(uv, uv_count),
            indices: many(indices, index_count),
            one_side: one_side != 0,
        }
    };
    // a mesh of a model that was accepted, and one pass over it
    let (mut tally, b) = (Tally::default(), Budget::endless());
    let answer = tangents(source, &mut tally, &b);
    unsafe { give(pack::pack_tangents(answer, tally, &b), out_len) }
}

unsafe fn many<'a, T>(at: *const T, n: usize) -> &'a [T] {
    if at.is_null() || n == 0 { &[] } else { unsafe { core::slice::from_raw_parts(at, n) } }
}

/// Gives a block of [`cxrs_mdl_parse`] or [`cxrs_mdl_tangents`] back at once, for a caller that knows nobody else has a part
/// of it; null does nothing.
///
/// # Safety
/// `block` and `len` must be what one of those calls gave, and not given back or dead yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_block_free(block: *mut u8, len: usize) {
    if !block.is_null() {
        drop(unsafe { Block::back(block, len) });
    }
}

/// Nobody holds this block any more; somebody may still be reading it. It goes behind the next [`cxrs_mdl_blocks_edge`] that is
/// quiet. Any thread.
///
/// # Safety
/// As for [`cxrs_mdl_block_free`], but for null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_block_dead(block: *mut u8, len: usize) {
    workers::dead(unsafe { Block::back(block, len) });
}

/// The start of a frame, on the game's thread. `quiet`: no thread it waits for is at work, so nobody reads the blocks that are
/// dead by now. Returns the bytes given back since the last call.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_blocks_edge(quiet: u8) -> i64 {
    workers::frame_edge(quiet != 0)
}

/// Gives back every block the game let go of that no worker has in hand. 0 when one has.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_blocks_settle() -> i32 {
    i32::from(workers::settle())
}

/// The process ends: nothing is given back from here on, for it drops all of it at once.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_blocks_end() {
    workers::end();
}

/// Blocks handed out and not given back yet, by every thread.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_blocks_live() -> i64 {
    blocks::live().0
}

/// Their bytes.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_blocks_live_bytes() -> i64 {
    blocks::live().1
}

/// The engine's number for a file's controller id, by the class of its node.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_engine_controller_id(file: i32, kind_class: u8) -> i32 {
    engine_controller_id(file, kind_class)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &[u8] = b"newmodel M\nbeginmodelgeom M\nnode trimesh Part\nparent NULL\nbitmap Wall\nverts 3\n0 0 0\n1 0 0\n0 1 0\n\
        tverts 3\n0 0 0\n1 0 0\n0 1 0\nfaces 1\n0 1 2 1 0 1 2 1\nendnode\nendmodelgeom M\ndonemodel M\n";

    unsafe extern "C" fn named(ctx: *mut c_void, names: *const u8, len: usize) -> i32 {
        assert_eq!(unsafe { bytes_from_raw(names, len) }, b"\x04\0\0\0wall");
        unsafe { *ctx.cast::<i32>() }
    }

    unsafe extern "C" fn hint(_: *mut c_void, name: *const u8, len: usize, hint: *mut i32) -> i32 {
        assert_eq!(unsafe { bytes_from_raw(name, len) }, b"wall");
        unsafe { hint.write(2) };
        0
    }

    fn take(block: *mut u8, len: usize) -> Vec<u8> {
        let bytes = unsafe { bytes_from_raw(block, len) }.to_vec();
        unsafe { cxrs_mdl_block_free(block, len) };
        bytes
    }

    /// One test and no more, for the count is the whole library's.
    #[test]
    fn a_block_is_counted_until_it_is_given_back() {
        let before = (cxrs_mdl_blocks_live(), cxrs_mdl_blocks_live_bytes());
        let mut len = 0;
        for answer in [0, 1] {
            let mut answer = answer;
            let ctx = (&raw mut answer).cast();
            let block = unsafe { cxrs_mdl_parse(FILE.as_ptr(), FILE.len(), Some(named), Some(hint), ctx, &mut len) };
            assert_eq!((cxrs_mdl_blocks_live(), cxrs_mdl_blocks_live_bytes()), (before.0 + 1, before.1 + len as i64));
            assert_eq!(take(block, len)[0] == 0, answer != 0, "an answer that says stop is a refusal");
        }
        let block = unsafe { cxrs_mdl_parse(core::ptr::null(), 0, None, None, core::ptr::null_mut(), &mut len) };
        assert_eq!(take(block, len)[0], 0);
        let (p, i) = ([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], [0u32, 1, 2]);
        let uv = [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]];
        let block = unsafe { cxrs_mdl_tangents(p.as_ptr(), 3, p.as_ptr(), 3, uv.as_ptr(), 3, i.as_ptr(), 3, 0, &mut len) };
        assert_eq!(take(block, len).len(), (9 + 4usize).next_multiple_of(pack::ALIGN) + 3 * 16 + 4 + 4);
        unsafe { cxrs_mdl_block_free(core::ptr::null_mut(), 0) };
        assert_eq!((cxrs_mdl_blocks_live(), cxrs_mdl_blocks_live_bytes()), before);

        // one that died goes behind the next quiet start of a frame: no worker runs here, so this thread gives it back
        let block = unsafe { cxrs_mdl_parse(core::ptr::null(), 0, None, None, core::ptr::null_mut(), &mut len) };
        unsafe { cxrs_mdl_block_dead(block, len) };
        assert_eq!((cxrs_mdl_blocks_edge(0), cxrs_mdl_blocks_settle(), cxrs_mdl_blocks_live()), (0, 1, before.0 + 1));
        assert_eq!((cxrs_mdl_blocks_edge(1), cxrs_mdl_blocks_live()), (0, before.0));
        assert_eq!((cxrs_mdl_blocks_edge(0), cxrs_mdl_blocks_edge(0)), (len as i64, 0));
    }
}
