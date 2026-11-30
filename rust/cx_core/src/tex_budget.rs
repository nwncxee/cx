#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub const FALLBACK_BYTES: i64 = 1024i64 << 20;
pub const HEAP_TENTHS: i64 = 9;

#[cfg(verus_keep_ghost)]
verus! {
    pub spec const SPEC_FALLBACK_BYTES: int = 1073741824;
    pub spec const SPEC_HEAP_TENTHS: int = 9;
}

/// Select the device heap budget figure: VMA's budget when positive, else the heap size.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        vma_budget_bytes > 0 ==> r == vma_budget_bytes,
        vma_budget_bytes <= 0 ==> r == heap_size_bytes,
))]
pub fn select_heap_budget(vma_budget_bytes: i64, heap_size_bytes: i64) -> i64 {
    if vma_budget_bytes > 0 {
        vma_budget_bytes
    } else {
        heap_size_bytes
    }
}

/// Texture budget in bytes for one period:
/// - explicit `tex_cache_mib > 0` overrides with `tex_cache_mib * 1 MiB`
/// - else `heap_budget_bytes <= 0` falls back to `1024 MiB`
/// - else `max(0, (heap_budget_bytes / 10) * 9 - other_bytes)`, overflow-free for all `i64`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        tex_cache_mib > 0 ==> r as int == (tex_cache_mib as int) * 1048576,
        tex_cache_mib <= 0 && heap_budget_bytes <= 0 ==> r as int == SPEC_FALLBACK_BYTES,
        tex_cache_mib <= 0 && heap_budget_bytes > 0 && other_bytes >= 0 ==> (
            r as int == if ((heap_budget_bytes as int) / 10) * SPEC_HEAP_TENTHS > other_bytes as int {
                ((heap_budget_bytes as int) / 10) * SPEC_HEAP_TENTHS - other_bytes as int
            } else {
                0
            }
        ),
))]
pub fn bytes_for(tex_cache_mib: i32, heap_budget_bytes: i64, other_bytes: i64) -> i64 {
    if tex_cache_mib > 0 {
        return (tex_cache_mib as i64) * 1_048_576;
    }
    if heap_budget_bytes <= 0 {
        return 1_073_741_824;
    }
    let share = (heap_budget_bytes / 10) * 9;
    if other_bytes >= share {
        0
    } else if other_bytes >= 0 {
        share - other_bytes
    } else {
        // Negative `other_bytes` cannot arise in practice, but clamp safely against `i64::MAX`.
        let extra = if other_bytes == i64::MIN {
            i64::MAX
        } else {
            -other_bytes
        };
        if extra >= i64::MAX - share {
            i64::MAX
        } else {
            share + extra
        }
    }
}

/// Clamp over-budget bytes at zero.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        r as int == if bytes > 0 { bytes as int } else { 0 },
))]
pub fn clamp_over(bytes: i64) -> i64 {
    if bytes > 0 {
        bytes
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: i64 = 1 << 20;

    #[test]
    fn budget_examples_match_residency_spec() {
        assert_eq!(bytes_for(-1, 5169 * MIB, 2600 * MIB) >> 20, 2052);
        assert_eq!(bytes_for(2048, 5169 * MIB, 2600 * MIB) >> 20, 2048);
        assert_eq!(bytes_for(-1, 2000 * MIB, 2600 * MIB), 0);
        assert_eq!(bytes_for(-1, 0, 300 * MIB), FALLBACK_BYTES);
        assert_eq!(
            bytes_for(-1, select_heap_budget(6400 * MIB, 8000 * MIB), 1000 * MIB) >> 20,
            4760
        );
        assert_eq!(bytes_for(-1, i64::MAX, i64::MIN), i64::MAX);
        assert_eq!(clamp_over(-5), 0);
        assert_eq!(clamp_over(42), 42);
    }
}
