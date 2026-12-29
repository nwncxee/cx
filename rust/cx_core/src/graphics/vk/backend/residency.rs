//! Residency, memory, and pipeline cache (`VkBackend.{Residency,Memory,Cache}`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

/// True when an image's usage merits high VRAM residency priority (`VkBackend.PriorityOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((image_use & (IMAGE_USE_COLOR_TARGET | IMAGE_USE_DEPTH_TARGET | IMAGE_USE_STORAGE)) != 0),
))]
pub const fn vk_image_is_high_priority(image_use: u16) -> bool {
    (image_use & (IMAGE_USE_COLOR_TARGET | IMAGE_USE_DEPTH_TARGET | IMAGE_USE_STORAGE)) != 0
}

/// True when a buffer's memory kind merits high VRAM residency priority (`VkBackend.PriorityOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (memory_kind == MEMORY_KIND_DEVICE),
))]
pub const fn vk_buffer_is_high_priority(memory_kind: u8) -> bool {
    memory_kind == MEMORY_KIND_DEVICE
}

/// Overflow policy when device-local memory is exhausted for an image (`VkBackend.OverflowOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == OVERFLOW_REFUSE || r == OVERFLOW_SYSTEM_RAM,
        ((image_use & IMAGE_USE_NO_SPILL) != 0) ==> r == OVERFLOW_REFUSE,
))]
pub const fn vk_image_overflow_policy(image_use: u16) -> u8 {
    if (image_use & IMAGE_USE_NO_SPILL) == 0 && vk_image_is_high_priority(image_use) {
        OVERFLOW_SYSTEM_RAM
    } else {
        OVERFLOW_REFUSE
    }
}

/// Overflow policy when device-local memory is exhausted for a buffer (`VkBackend.OverflowOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == OVERFLOW_REFUSE || r == OVERFLOW_SYSTEM_RAM,
        ((buffer_use & (BUFFER_USE_VERTEX | BUFFER_USE_INDEX)) != 0) <==> r == OVERFLOW_REFUSE,
))]
pub const fn vk_buffer_overflow_policy(buffer_use: u8) -> u8 {
    if (buffer_use & (BUFFER_USE_VERTEX | BUFFER_USE_INDEX)) != 0 {
        OVERFLOW_REFUSE
    } else {
        OVERFLOW_SYSTEM_RAM
    }
}

/// The largest piece of memory a growing buffer is given at once. Well under the allocator's blocks, so it goes into
/// room other resources left in them.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROWING_PIECE: i64 = 8_388_608;

/// The smallest piece: what a small evicted texture leaves, wherever in a block it was. A growing buffer's sizes are
/// multiples of it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROWING_LEAST: i64 = 262_144;

/// The bytes a growing buffer of `size` is backed up to when `asked` bytes of it are wanted: whole pieces, as far as
/// it goes. 0 when nothing is asked for.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        size >= 0 ==> 0 <= r <= size,
        0 < asked <= size ==> r >= asked,
        r == size || r % GROWING_PIECE == 0,
))]
pub const fn vk_growing_aim(asked: i64, size: i64) -> i64 {
    if asked <= 0 || size <= 0 {
        return 0;
    }
    if asked >= size {
        return size;
    }
    let short = asked % GROWING_PIECE;
    let over = if short == 0 { 0 } else { GROWING_PIECE - short };
    if over >= size - asked {
        size
    } else {
        asked + over
    }
}

/// True when `vk_result` reports heap exhaustion (`VkBackend.NoRoom`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (vk_result == VK_ERROR_OUT_OF_DEVICE_MEMORY || vk_result == VK_ERROR_OUT_OF_HOST_MEMORY),
))]
pub const fn vk_is_no_room_result(vk_result: i32) -> bool {
    vk_result == VK_ERROR_OUT_OF_DEVICE_MEMORY || vk_result == VK_ERROR_OUT_OF_HOST_MEMORY
}

/// Exact overflow-free 80% (`4/5`) headroom check: `device_block_bytes < 0.8 * device_local_size`
/// (`VkBackend.RoomToMoveBack`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        device_local_size <= 0 ==> !r,
        (device_local_size > 0 && device_block_bytes >= 0) ==> (
            r <==> (5 * (device_block_bytes as int) < 4 * (device_local_size as int))
        ),
))]
pub const fn vk_room_to_move_back(device_block_bytes: i64, device_local_size: i64) -> bool {
    if device_local_size <= 0 {
        return false;
    }
    if device_block_bytes < 0 {
        return true;
    }
    device_block_bytes < device_local_size - (device_local_size / 5)
}

/// Combined residency move-back trigger check (`VkBackend.MoveBackCheck`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!has_spilled || frame < next_move_back || device_local_size <= 0) ==> !r,
))]
pub const fn vk_should_try_move_back(
    has_spilled: bool,
    frame: i64,
    next_move_back: i64,
    device_block_bytes: i64,
    device_local_size: i64,
) -> bool {
    has_spilled
        && frame >= next_move_back
        && vk_room_to_move_back(device_block_bytes, device_local_size)
}

/// Next frame eligible for a move-back retry (`frame + MOVE_BACK_PERIOD`, saturating).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        frame <= i64::MAX - MOVE_BACK_PERIOD ==> r == frame + MOVE_BACK_PERIOD,
        frame > i64::MAX - MOVE_BACK_PERIOD ==> r == i64::MAX,
))]
pub const fn vk_next_move_back_frame(frame: i64) -> i64 {
    if frame <= i64::MAX - MOVE_BACK_PERIOD {
        frame + MOVE_BACK_PERIOD
    } else {
        i64::MAX
    }
}

/// The size of the readback to ask for after one of `asked` bytes found no room: half of it, never under `least`.
/// 0 when `least` itself was refused, so a caller asks a bounded number of times.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        asked <= least || least <= 0 ==> r == 0,
        asked > least && least > 0 ==> least <= r < asked,
))]
pub const fn vk_readback_next_ask(asked: i64, least: i64) -> i64 {
    if least <= 0 || asked <= least {
        0
    } else if asked / 2 > least {
        asked / 2
    } else {
        least
    }
}

/// Rows of an image level, `row_bytes` each (a row of blocks for a compressed format), that the next readback
/// piece takes: what is left of the level, or as many as `room` holds.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        row_bytes <= 0 || rows_left <= 0 || room < row_bytes ==> r == 0,
        row_bytes > 0 && rows_left > 0 && room >= row_bytes ==> 1 <= r <= rows_left,
        r > 0 ==> r <= room / row_bytes,
))]
pub const fn vk_readback_rows(row_bytes: i64, rows_left: i32, room: i64) -> i32 {
    if row_bytes <= 0 || rows_left <= 0 || room < row_bytes {
        return 0;
    }
    let fit = room / row_bytes;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(fit >= 1) by(nonlinear_arith)
            requires fit == room / row_bytes, room >= row_bytes, row_bytes > 0;
    }
    if fit < rows_left as i64 {
        fit as i32
    } else {
        rows_left
    }
}

/// True when every device-local memory type is also host-visible (integrated / unified memory)
/// (`VkBackend.UnifiedMemory`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (forall|i: int| 0 <= i < type_flags@.len() ==>
            !((type_flags@[i] & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) != 0
                && (type_flags@[i] & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) == 0)),
))]
pub fn vk_is_unified_memory(type_flags: &[u32]) -> bool {
    let n = type_flags.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == type_flags.len(),
                forall|k: int| 0 <= k < i as int ==>
                    !((type_flags@[k] & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) != 0
                        && (type_flags@[k] & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) == 0),
            ]);
            verus_builtin::decreases(n - i);
        });
        let f = type_flags[i];
        if (f & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) != 0
            && (f & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) == 0
        {
            return false;
        }
        i += 1;
    }
    true
}

/// The memory type `ty` (property flags, heap index) takes no room outside the device-local heaps that the CPU could use:
/// it is on one, or the CPU cannot see it.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((ty.0 & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) != 0 ==>
            ((ty.1 as int) < heap_flags@.len() && (heap_flags@[ty.1 as int] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0)),
))]
const fn host_type_on_device(ty: (u32, u32), heap_flags: &[u32]) -> bool {
    (ty.0 & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) == 0
        || ((ty.1 as usize) < heap_flags.len() && (heap_flags[ty.1 as usize] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0)
}

/// True when all memory the CPU can see sits on the device-local heaps, `types` being each type's property flags and heap:
/// a readback then takes its room from the heap the textures fill (`VkBackend.HostSharesDevice`). A type only the GPU sees
/// says nothing about it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (forall|i: int| 0 <= i < types@.len() ==>
            ((types@[i].0 & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) != 0 ==>
                ((types@[i].1 as int) < heap_flags@.len()
                    && (heap_flags@[types@[i].1 as int] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0))),
))]
pub fn vk_host_shares_device(types: &[(u32, u32)], heap_flags: &[u32]) -> bool {
    let n = types.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == types.len(),
                forall|k: int| 0 <= k < i as int ==>
                    ((types@[k].0 & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) != 0 ==>
                        ((types@[k].1 as int) < heap_flags@.len()
                            && (heap_flags@[types@[k].1 as int] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0)),
            ]);
            verus_builtin::decreases(n - i);
        });
        if !host_type_on_device(types[i], heap_flags) {
            return false;
        }
        i += 1;
    }
    true
}

/// What the no-room protocol asks for when an eviction makes no room for the refused resource.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EVICT_NOTHING: i64 = -1;

/// Bytes to evict for a refused buffer of `bytes` that the CPU writes: its own where the CPU's memory is on the heaps the
/// textures fill (`host_shares_device`, [`vk_host_shares_device`]), [`EVICT_NOTHING`] where a texture's memory cannot hold it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        host_shares_device ==> r >= 1 && r >= bytes && (bytes >= 1 ==> r == bytes),
        !host_shares_device ==> r == EVICT_NOTHING,
))]
pub const fn vk_upload_evict_wanted(bytes: i64, host_shares_device: bool) -> i64 {
    if !host_shares_device {
        EVICT_NOTHING
    } else if bytes < 1 {
        1
    } else {
        bytes
    }
}

/// True when any memory type supports `VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT`
/// (`VkBackend.HasLazyMemory`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (exists|i: int| 0 <= i < type_flags@.len()
            && (type_flags@[i] & VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT) != 0),
))]
pub fn vk_has_lazy_memory(type_flags: &[u32]) -> bool {
    let n = type_flags.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == type_flags.len(),
                forall|k: int| 0 <= k < i as int ==>
                    (type_flags@[k] & VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT) == 0,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (type_flags[i] & VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT) != 0 {
            return true;
        }
        i += 1;
    }
    false
}

/// Tightly packed byte size of one mip of one layer (`VkBackend.LevelBytes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        w >= 0 && h >= 0 && d >= 0 && mip >= 0,
        w <= 65_536 && h <= 65_536 && d <= 4_096,
    ensures
        r >= 1,
))]
pub fn vk_level_bytes(kind: u8, fmt: u8, w: i32, h: i32, d: i32, mip: i32) -> i64 {
    let lw = mip_dim(w, mip) as i64;
    let lh = mip_dim(h, mip) as i64;
    if fmt_is_compressed(fmt) {
        let bw = (lw + 3) / 4;
        let bh = (lh + 3) / 4;
        let bb = fmt_block_bytes(fmt) as i64;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(1 <= bw <= 16_385 && 1 <= bh <= 16_385);
            assert(1 <= bw * bh <= 16_385i64 * 16_385i64) by(nonlinear_arith)
                requires 1 <= bw <= 16_385, 1 <= bh <= 16_385;
            assert(1 <= (bw * bh) * bb <= 16_385i64 * 16_385i64 * 16i64) by(nonlinear_arith)
                requires 1 <= bw * bh <= 16_385i64 * 16_385i64, 1 <= bb <= 16;
        }
        (bw * bh) * bb
    } else {
        let lz = if kind == IMAGE_KIND_TEX3D {
            mip_dim(d, mip) as i64
        } else {
            1
        };
        let tb = fmt_texel_bytes(fmt) as i64;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(1 <= lw <= 65_536 && 1 <= lh <= 65_536 && 1 <= lz <= 4_096 && 1 <= tb <= 16);
            assert(1 <= lw * lh <= 65_536i64 * 65_536i64) by(nonlinear_arith)
                requires 1 <= lw <= 65_536, 1 <= lh <= 65_536;
            assert(1 <= (lw * lh) * lz <= 65_536i64 * 65_536i64 * 4_096i64) by(nonlinear_arith)
                requires 1 <= lw * lh <= 65_536i64 * 65_536i64, 1 <= lz <= 4_096;
            assert(1 <= ((lw * lh) * lz) * tb <= 65_536i64 * 65_536i64 * 4_096i64 * 16i64) by(nonlinear_arith)
                requires 1 <= (lw * lh) * lz <= 65_536i64 * 65_536i64 * 4_096i64, 1 <= tb <= 16;
        }
        ((lw * lh) * lz) * tb
    }
}

/// Tightly packed byte size of every mip, layer, and sample of an image (`VkBackend.ImageBytes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        w >= 0 && h >= 0 && d >= 0 && mips >= 0 && mips <= 32,
        w <= 65_536 && h <= 65_536 && d <= 4_096,
        layers >= 0 && layers <= 16_384,
        samples >= 0 && samples <= 64,
    ensures
        r >= 0,
))]
pub fn vk_image_bytes(
    kind: u8,
    fmt: u8,
    w: i32,
    h: i32,
    d: i32,
    mips: i32,
    layers: i32,
    samples: i32,
) -> i64 {
    let mut sum: i64 = 0;
    let mut m: i32 = 0;
    while m < mips {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= m <= mips,
                mips <= 32,
                w >= 0 && h >= 0 && d >= 0,
                w <= 65_536 && h <= 65_536 && d <= 4_096,
                sum >= 0,
            ]);
            verus_builtin::decreases(mips - m);
        });
        let lb = vk_level_bytes(kind, fmt, w, h, d, m);
        sum = if sum <= i64::MAX - lb {
            sum + lb
        } else {
            i64::MAX
        };
        m += 1;
    }
    let eff_layers = image_effective_layers(kind, layers) as i64;
    let eff_samples = if samples > 1 { samples as i64 } else { 1 };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= eff_layers <= 98_304 && 1 <= eff_samples <= 64);
        assert(0 <= eff_layers * eff_samples <= 98_304i64 * 64i64) by(nonlinear_arith)
            requires 0 <= eff_layers <= 98_304, 1 <= eff_samples <= 64;
    }
    let mult = eff_layers * eff_samples;
    if mult == 0 {
        0
    } else if sum <= i64::MAX / mult {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= sum * mult <= i64::MAX) by(nonlinear_arith)
                requires 0 <= sum, 1 <= mult, sum <= i64::MAX / mult;
        }
        sum * mult
    } else {
        i64::MAX
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        card > 0,
        size <= card,
        cap <= card,
    ensures
        r <= cap,
))]
fn mul_div_mib_floor(cap: u64, size: u64, card: u64) -> u64 {
    let scaled = ((cap as u128) * (size as u128) / (card as u128)) as u64;
    (scaled >> 20) << 20
}

/// Distribute `cap_mib` MiB across device-local heaps proportionally in whole MiB, leaving
/// non-device-local heaps at `VK_WHOLE_SIZE` (`VkBackend.HeapLimits`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        heap_sizes@.len() == heap_flags@.len(),
        out_limits@.len() >= heap_sizes@.len(),
        heap_sizes@.len() <= MAX_MEMORY_HEAPS,
    ensures
        r.applied == 0 || r.applied == 1,
        cap_mib <= 0 ==> r.applied == 0,
        r.card_bytes >= 0,
))]
pub fn vk_compute_heap_limits(
    cap_mib: i64,
    heap_sizes: &[u64],
    heap_flags: &[u32],
    out_limits: &mut [u64],
) -> HeapLimitResult {
    if cap_mib <= 0 || cap_mib > (i64::MAX / 1_048_576i64) {
        return HeapLimitResult {
            card_bytes: 0,
            applied: 0,
            _pad: [0; 7],
        };
    }
    let n = heap_sizes.len();
    let mut card: u64 = 0;
    let mut last: i32 = -1;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == heap_sizes.len(),
                n == heap_flags.len(),
                n <= MAX_MEMORY_HEAPS,
                card <= i64::MAX as u64,
                last >= -1,
                last < i as int,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (heap_flags[i] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0 {
            let sz = heap_sizes[i];
            let capped_sz = if sz <= i64::MAX as u64 { sz } else { i64::MAX as u64 };
            card = if card <= (i64::MAX as u64) - capped_sz {
                card + capped_sz
            } else {
                i64::MAX as u64
            };
            last = i as i32;
        }
        i += 1;
    }
    let cap: u64 = (cap_mib as u64) * 1_048_576u64;
    if last < 0 || cap >= card {
        return HeapLimitResult {
            card_bytes: card as i64,
            applied: 0,
            _pad: [0; 7],
        };
    }
    let out_len = out_limits.len();
    let mut given: u64 = 0;
    let mut j: usize = 0;
    while j < out_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= out_len,
                out_len == out_limits.len(),
                out_len >= n,
                n == heap_sizes.len(),
                n == heap_flags.len(),
                n <= MAX_MEMORY_HEAPS,
                given <= cap,
                cap < card,
                card <= i64::MAX as u64,
                last >= 0,
                (last as usize) < n,
            ]);
            verus_builtin::decreases(out_len - j);
        });
        out_limits[j] = VK_WHOLE_SIZE;
        if j < n && (heap_flags[j] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0 {
            let rem = cap - given;
            let share = if j as i32 == last {
                rem
            } else {
                let sz_clamped = if heap_sizes[j] <= card { heap_sizes[j] } else { card };
                let s = mul_div_mib_floor(cap, sz_clamped, card);
                if s > rem { rem } else { s }
            };
            out_limits[j] = share;
            given += share;
        }
        j += 1;
    }
    HeapLimitResult {
        card_bytes: card as i64,
        applied: 1,
        _pad: [0; 7],
    }
}

/// Index of the largest device-local heap, or `-1` if none exists (`VkBackend.LargestHeap`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        heap_sizes@.len() == heap_flags@.len(),
        heap_sizes@.len() <= MAX_MEMORY_HEAPS,
    ensures
        r >= -1 && r < heap_sizes@.len() as int,
        r >= 0 ==> (heap_flags@[r as int] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0,
))]
pub fn vk_largest_device_local_heap(heap_sizes: &[u64], heap_flags: &[u32]) -> i32 {
    let n = heap_sizes.len();
    let mut best: i32 = -1;
    let mut best_sz: u64 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == heap_sizes.len(),
                n == heap_flags.len(),
                n <= MAX_MEMORY_HEAPS,
                best >= -1 && best < i as int,
                best >= 0 ==> (heap_flags@[best as int] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (heap_flags[i] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0 && heap_sizes[i] > best_sz {
            best_sz = heap_sizes[i];
            best = i as i32;
        }
        i += 1;
    }
    best
}

/// Normalize an allocation label for VRAM owner grouping (`VkBackend.Owners`):
/// labels starting with `"tex "` collapse to `"tex"`; all other labels drop ASCII digits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(written =>
    ensures
        written <= old(out)@.len(),
        written <= label@.len(),
))]
pub fn vk_normalize_owner_label(label: &[u8], out: &mut [u8]) -> usize {
    if label.len() >= 4
        && label[0] == b't'
        && label[1] == b'e'
        && label[2] == b'x'
        && label[3] == b' '
    {
        if out.len() < 3 {
            return 0;
        }
        out[0] = b't';
        out[1] = b'e';
        out[2] = b'x';
        return 3;
    }
    let n = label.len();
    let cap = out.len();
    let mut i: usize = 0;
    let mut w: usize = 0;
    while i < n && w < cap {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                w <= i,
                w <= cap,
                n == label.len(),
                cap == out.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = label[i];
        if !(b >= b'0' && b <= b'9') {
            out[w] = b;
            w += 1;
        }
        i += 1;
    }
    w
}

/// Validate a standard Vulkan `VkPipelineCacheHeaderVersionOne` blob header (32 bytes):
/// checks header length >= 32, header version == 1, vendor ID, device ID, and 16-byte UUID.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        data@.len() < CACHE_HEADER_MIN_BYTES ==> !r,
))]
pub fn vk_pipeline_cache_header_valid(
    data: &[u8],
    expected_vendor: u32,
    expected_device: u32,
    expected_uuid: &[u8; 16],
) -> bool {
    if data.len() < CACHE_HEADER_MIN_BYTES {
        return false;
    }
    let hdr_size = (data[0] as u32)
        | ((data[1] as u32) << 8)
        | ((data[2] as u32) << 16)
        | ((data[3] as u32) << 24);
    let hdr_ver = (data[4] as u32)
        | ((data[5] as u32) << 8)
        | ((data[6] as u32) << 16)
        | ((data[7] as u32) << 24);
    let vendor = (data[8] as u32)
        | ((data[9] as u32) << 8)
        | ((data[10] as u32) << 16)
        | ((data[11] as u32) << 24);
    let device = (data[12] as u32)
        | ((data[13] as u32) << 8)
        | ((data[14] as u32) << 16)
        | ((data[15] as u32) << 24);
    if hdr_size < CACHE_HEADER_MIN_BYTES as u32
        || hdr_ver != CACHE_HEADER_VERSION_ONE
        || vendor != expected_vendor
        || device != expected_device
    {
        return false;
    }
    let mut i: usize = 0;
    while i < 16 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 16,
                data.len() >= CACHE_HEADER_MIN_BYTES,
            ]);
            verus_builtin::decreases(16 - i);
        });
        if data[16 + i] != expected_uuid[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Pre-query dirty/busy gate for `VkBackend.SavePipelineCache`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == CACHE_SAVE_SKIP || r == CACHE_SAVE_PROCEED,
        (!dirty || !has_cache || (!wait && writer_alive)) <==> r == CACHE_SAVE_SKIP,
))]
pub const fn vk_pipeline_cache_can_start_save(
    dirty: bool,
    has_cache: bool,
    wait: bool,
    writer_alive: bool,
) -> u8 {
    if !dirty || !has_cache || (!wait && writer_alive) {
        CACHE_SAVE_SKIP
    } else {
        CACHE_SAVE_PROCEED
    }
}

/// Size-threshold gate for `vkGetPipelineCacheData` byte count (`0 < n <= i32::MAX`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (data_size > 0 && data_size <= i32::MAX as usize),
))]
pub const fn vk_pipeline_cache_size_valid(data_size: usize) -> bool {
    data_size > 0 && data_size <= i32::MAX as usize
}
