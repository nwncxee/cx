use cx_core::graphics::dirty_spans::{CAP, DirtySpans};

#[inline]
unsafe fn spans_mut<'a>(ptr: *mut DirtySpans) -> Option<&'a mut DirtySpans> {
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { &mut *ptr };
    if (s.n as usize) > CAP {
        s.n = 0;
    }
    Some(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spans_add(spans: *mut DirtySpans, from: i32, to: i32) {
    if let Some(s) = unsafe { spans_mut(spans) } {
        s.add(from, to);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spans_all(spans: *mut DirtySpans, high: i32) {
    if let Some(s) = unsafe { spans_mut(spans) } {
        s.all(high);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spans_clear(spans: *mut DirtySpans) {
    if let Some(s) = unsafe { spans_mut(spans) } {
        s.clear();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spans_keep(spans: *mut DirtySpans, dst: i32, src: i32) {
    if let Some(s) = unsafe { spans_mut(spans) } {
        if dst >= 0 && src >= dst && (src as usize) < (s.n as usize) {
            s.keep(dst as usize, src as usize);
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_spans_cut(spans: *mut DirtySpans, kept: i32) {
    if let Some(s) = unsafe { spans_mut(spans) } {
        if kept >= 0 && (kept as u32) <= s.n {
            s.cut(kept as u32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_spans_roundtrip_and_null_safe() {
        unsafe {
            cxrs_spans_add(core::ptr::null_mut(), 0, 10);
            let mut s = DirtySpans::new();
            cxrs_spans_add(&mut s, 0, 10);
            cxrs_spans_add(&mut s, 20, 30);
            cxrs_spans_add(&mut s, 40, 50);
            assert_eq!(s.n, 3);
            cxrs_spans_keep(&mut s, 0, 1);
            cxrs_spans_cut(&mut s, 1);
            assert_eq!(s.n, 1);
            assert_eq!((s.from[0], s.to[0]), (20, 30));
            cxrs_spans_all(&mut s, 100);
            assert_eq!(s.n, 1);
            assert_eq!((s.from[0], s.to[0]), (0, 100));
            cxrs_spans_clear(&mut s);
            assert_eq!(s.n, 0);
        }
    }
}
