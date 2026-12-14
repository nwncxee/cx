use cx_core::graphics::tex_budget::{bytes_for, clamp_over, select_heap_budget};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_budget_select_heap(vma_budget_bytes: i64, heap_size_bytes: i64) -> i64 {
    select_heap_budget(vma_budget_bytes, heap_size_bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_budget_bytes_for(
    tex_cache_mib: i32,
    heap_budget_bytes: i64,
    other_bytes: i64,
) -> i64 {
    bytes_for(tex_cache_mib, heap_budget_bytes, other_bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_budget_clamp_over(bytes: i64) -> i64 {
    clamp_over(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_tex_budget_basic() {
        const MIB: i64 = 1 << 20;
        assert_eq!(cxrs_tex_budget_select_heap(0, 8000 * MIB), 8000 * MIB);
        assert_eq!(cxrs_tex_budget_bytes_for(-1, 5169 * MIB, 2600 * MIB) >> 20, 2052);
        assert_eq!(cxrs_tex_budget_clamp_over(-10), 0);
    }
}
