use super::*;
use alloc::{vec, vec::Vec};
use core::mem::MaybeUninit;
use core::ptr::{null, null_mut};
use core::sync::atomic::Ordering::Relaxed;

use crate::formats::mtr::{cxrs_mtr_free, cxrs_mtr_parse};

fn laid() -> Vec<i32> {
    LAYOUT.iter().map(|&n| n as i32).collect()
}

/// A table as C# has one, to be given back.
pub(in crate::alloy) fn table() -> *mut Table {
    // SAFETY: as many numbers as are said.
    let t = unsafe { cxrs_content_new(laid().as_ptr(), LAYOUT.len() as i32) };
    assert!(!t.is_null());
    t
}

const NO_ONE: Live = Live { row: -7, owner: -7, obj: 7, filled: -7 };

#[test]
fn a_table_is_made_only_for_structs_laid_out_alike() {
    let mut other = laid();
    *other.last_mut().unwrap() += 4;
    let short = laid()[1..].to_vec().into_boxed_slice();
    // SAFETY: as many numbers as are said, and null is nobody's.
    unsafe {
        assert!(cxrs_content_new(null(), LAYOUT.len() as i32).is_null());
        assert!(cxrs_content_new(other.as_ptr(), other.len() as i32).is_null());
        assert!(cxrs_content_new(short.as_ptr(), short.len() as i32).is_null());
        cxrs_content_free(null_mut());
    }
}

#[test]
fn rows_are_made_listed_and_given_back() {
    let t = table();
    // SAFETY: every list is as long as it says.
    unsafe {
        let head = &*cxrs_content_head(t);
        assert_eq!((cxrs_content_row(t, 3, 0, 1), cxrs_content_row(t, 3, 9, 0), cxrs_content_row(t, 3, 9, 1), cxrs_content_row(t, 4, 0, 2)), (0, -1, 1, 2));
        assert_eq!((cxrs_content_row(t, 3, 9, 0), cxrs_content_row(t, -1, 0, 1), head.used.load(Relaxed)), (1, -2, 3));

        let mut version = 0;
        let mut live = vec![NO_ONE; 2].into_boxed_slice();
        assert_eq!(cxrs_content_live(t, live.as_mut_ptr(), 2, &mut version), 3);
        assert_eq!((live[1].row, live[1].owner, live[1].obj, version), (1, 3, 9, head.version.load(Relaxed)));
        assert_eq!((cxrs_content_live(t, null_mut(), 5, null_mut()), cxrs_content_live(t, live.as_mut_ptr(), -1, null_mut())), (3, 3));

        let handles = vec![[1u64, 0, 3, 4], [5, 6, 7, 8]].into_boxed_slice();
        live[1].owner = 8; // not its owner any more
        assert_eq!(cxrs_content_palettes(t, live.as_mut_ptr(), handles.as_ptr(), 2, 77), 1);
        assert_eq!((live[0].filled, live[1].filled), (1, 0));
        assert_eq!((cxrs_content_palettes(t, live.as_mut_ptr(), null(), 2, 77), cxrs_content_palettes(t, null_mut(), handles.as_ptr(), 2, 77)), (0, 0));
        assert_eq!([(0, 3, 9), (0, 3, 9), (0, 4, 9), (0, -1, 9), (-1, 0, 9), (i32::MAX, 0, 9)].map(|(row, k, h)| cxrs_content_handle(t, row, k, h)), [1, 0, 0, 0, 0, 0]);

        let (mut row, mut whose, mut span) = (Row::default(), NO_ONE, 5);
        assert_eq!((cxrs_content_at(t, 0, &mut row, &mut whose, &mut span), row.pal, whose.owner, span), (1, [1, 77, 3, 9], 3, 0));
        assert_eq!([-1, i32::MAX].map(|r| cxrs_content_at(t, r, null_mut(), null_mut(), null_mut())), [0, 0]);

        let epoch = head.epoch.load(Relaxed);
        cxrs_content_object(t, 9, 1);
        cxrs_content_stir(t);
        assert_eq!(head.epoch.load(Relaxed), epoch + 2);

        // while a GPU reads, what is given back waits for the ask made since
        cxrs_content_drawn(t, 1);
        cxrs_content_object(t, 9, 0);
        assert_eq!((head.used.load(Relaxed), head.parked.load(Relaxed), cxrs_content_row(t, 5, 0, 1)), (2, 1, 3));
        let ask = cxrs_content_ask(t);
        cxrs_content_passed(t, ask + 1);
        assert_eq!((ask != 0, cxrs_content_ask(t), head.parked.load(Relaxed)), (true, 0, 1));
        cxrs_content_passed(t, ask);
        assert_eq!((head.parked.load(Relaxed), cxrs_content_row(t, 6, 0, 1)), (0, 1));
        cxrs_content_release(t, 0, 3);
        cxrs_content_drawn(t, 0);
        assert_eq!((head.used.load(Relaxed), head.parked.load(Relaxed), head.freed.load(Relaxed)), (3, 0, 2));

        cxrs_content_limit(t, 3, 0);
        assert_eq!((head.cap.load(Relaxed), cxrs_content_row(t, 7, 0, 1), cxrs_content_short(t, 2), cxrs_content_short(t, 0)), (3, -1, 1, 0));
        cxrs_content_limit(t, -1, 0);
        let mut books = MaybeUninit::<Books>::uninit();
        cxrs_content_books(t, 1, books.as_mut_ptr());
        let b = books.assume_init_ref();
        assert_eq!((b.object_rows, b.room, b.pool_top, b.counts.handle_writes), ([0; 3], 256, 0, 5));
        cxrs_content_free(t);
    }
}

#[test]
fn a_row_is_filled_from_words_and_copied_whole() {
    let t = table();
    let file = b"parameter float fScale 1 2 3 4\nparameter int iMode 3\n".to_vec().into_boxed_slice();
    // the names, one behind the other, and an object's value for the second
    let text: Box<[u16]> = "fScaleiMode7".encode_utf16().collect();
    let head = vec![[0u32, 6, 3, 0], [6, 5, 1, 1], [6, 5, 11, 1]].into_boxed_slice();
    let mut view = MaybeUninit::uninit();
    // SAFETY: every list is as long as it says, and what a call may not read is null.
    unsafe {
        let m = cxrs_mtr_parse(file.as_ptr(), file.len(), view.as_mut_ptr());
        let row = cxrs_content_row(t, 3, 9, 1);
        let fill = |row, owner, obj, mtr: *const Material, uniforms, overs| {
            let due = Due { row, owner, obj, epoch: 6 };
            cxrs_content_fill_row(t, &due, mtr, head.as_ptr(), uniforms, overs, text.as_ptr(), text.len() as u32)
        };
        assert_eq!([fill(row, 4, 9, m, 2, 1), fill(row, 3, 8, m, 2, 1), fill(-1, -1, 0, m, 2, 1), fill(row, 3, 9, m, 2, 1)], [0, 0, 0, 1]);
        let mut lane = [0f32; 4];
        assert_eq!((cxrs_content_lane(t, row, 0, &mut lane), lane), (2, [1.0, 2.0, 3.0, 4.0]));
        assert_eq!((cxrs_content_lane(t, row, 1, &mut lane), lane), (2, [7.0, 0.0, 0.0, 0.0]), "the object's own");
        assert_eq!([(row, -1), (row, 2), (-1, 0), (i32::MAX, 0)].map(|(r, k)| cxrs_content_lane(t, r, k, null_mut())), [0; 4]);

        let bytes = cxrs_content_snapshot(t, null_mut(), 0, null_mut());
        assert_eq!(bytes, 16 + size_of::<Row>() + 16 * cxrs_content_span_of(2) as usize);
        let (mut rows, mut block) = (-1, vec![0xaau8; bytes].into_boxed_slice());
        assert_eq!((cxrs_content_snapshot(t, block.as_mut_ptr(), bytes - 1, null_mut()), block[0]), (bytes, 0xaa), "too little room: nothing is written");
        assert_eq!((cxrs_content_snapshot(t, block.as_mut_ptr(), bytes, &mut rows), rows, block[0]), (bytes, 1, 1));

        // no material, and no words: every lane is off
        let due = Due { row, owner: -1, obj: 0, epoch: -1 };
        assert_eq!((fill(row, -1, 0, null(), 2, 1), cxrs_content_lane(t, row, 0, &mut lane)), (1, 1));
        assert_eq!((cxrs_content_fill_row(t, &due, m, null(), 2, 1, null(), 0), cxrs_content_lane(t, row, 0, null_mut())), (1, 0));
        // a place past the text is no name, and a table that may not grow says so once
        let wild = vec![[u32::MAX, 5, 0, 0], [11, 2, 0, i32::MAX as u32], [0, 6, 3, u32::MAX]].into_boxed_slice();
        assert_eq!(cxrs_content_fill_row(t, &due, m, wild.as_ptr(), 3, 0, text.as_ptr(), text.len() as u32), 1);
        cxrs_content_limit(t, 0, 1);
        let other = cxrs_content_row(t, 5, 0, 1);
        assert_eq!([fill(other, 5, 0, m, 2, 1), fill(other, 5, 0, m, 2, 1)], [3, 2]);
        assert_eq!([-5, 0, 1, i32::MAX].map(|n| cxrs_content_span_of(n)), [0, 0, 2, span_of(CONTENT_LANES) as i32]);
        cxrs_mtr_free(m);
        cxrs_content_free(t);
    }
}
