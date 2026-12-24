use cx_core::graphics::tex_budget::{Period, select_heap_budget};
use cx_host::services::alloy::textures::budget;

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_budget_select_heap(vma_budget_bytes: i64, heap_size_bytes: i64) -> i64 {
    select_heap_budget(vma_budget_bytes, heap_size_bytes)
}

/// The current period, to read in place for as long as the process lives.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_budget_view() -> *const Period {
    budget()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_budget_begin(tex_cache_mib: i32, heap_budget_bytes: i64, other_bytes: i64) {
    budget().begin(tex_cache_mib, heap_budget_bytes, other_bytes);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_budget_count_evicted() {
    budget().count_evicted();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_budget_note_over(bytes: i64) {
    budget().note_over(bytes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::Ordering::Relaxed;

    #[test]
    fn a_period_is_read_where_it_is_kept() {
        const MIB: i64 = 1024 * 1024;
        assert_eq!(cxrs_tex_budget_select_heap(0, 8000 * MIB), 8000 * MIB);
        cxrs_tex_budget_begin(3, 0, 0);
        cxrs_tex_budget_count_evicted();
        cxrs_tex_budget_note_over(-10);
        // SAFETY: the period lives as long as the process.
        let p = unsafe { &*cxrs_tex_budget_view() };
        assert_eq!((p.bytes.load(Relaxed), p.models_evicted.load(Relaxed), p.over_bytes.load(Relaxed)), (3 * MIB, 1, 0));
    }
}
