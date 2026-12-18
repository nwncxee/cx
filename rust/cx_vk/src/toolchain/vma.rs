//! The staged Vulkan Memory Allocator (`libvma.so` / `vma.dll`), called through its C API: the allocator the
//! backend's buffers and images live in, and the CPU-only virtual blocks the mesh arena places geometry with.
//!
//! The `#[repr(C)]` VMA structs below are written against the header of the VMA the build stages (3.4.0, the
//! one the `Vortice.VulkanMemoryAllocator` 1.9.0 package carries), each with size and offset asserts for 64-bit targets: a struct VMA writes
//! into (`VmaAllocationInfo`, `VmaBudget`, `VmaStatistics`, `VmaTotalStatistics`) that were shorter here than
//! there would be a stack overwrite, so these are the contract and not a convenience.
//!
//! Thread contract: an [`Allocator`] is internally synchronized (created without
//! `VMA_ALLOCATOR_CREATE_EXTERNALLY_SYNCHRONIZED_BIT`), so any thread may allocate; the backend still allocates
//! only on the game thread and its pipeline workers allocate nothing. A [`VirtualBlock`] is NOT synchronized:
//! one caller at a time per block (the mesh arena calls it from the game thread only, under its gate).
//!
//! Nothing here allocates on the Rust heap: every VMA struct lives on the stack for one call.

use super::Toolchain;
use super::dylib::Library;
use crate::error::LineBuf;
use ash::vk;
use core::ffi::{c_char, c_void, CStr};
use core::fmt::Write;
use core::ptr::{self, NonNull};

/// The staged library's leaf name.
#[cfg(windows)]
pub const VMA_LIBRARY: &str = "vma.dll";
/// The staged library's leaf name.
#[cfg(not(windows))]
pub const VMA_LIBRARY: &str = "libvma.so";

// ---- VMA enums (vk_mem_alloc.h) ----

/// `VMA_ALLOCATOR_CREATE_EXT_MEMORY_BUDGET_BIT`.
const ALLOCATOR_EXT_MEMORY_BUDGET: u32 = 0x0000_0008;
/// `VMA_ALLOCATOR_CREATE_EXT_MEMORY_PRIORITY_BIT`.
const ALLOCATOR_EXT_MEMORY_PRIORITY: u32 = 0x0000_0040;

/// `VMA_MEMORY_USAGE_UNKNOWN`: only the flags choose (what a custom pool and `vmaAllocateMemory` take).
const USAGE_UNKNOWN: u32 = 0;
/// `VMA_MEMORY_USAGE_AUTO`: VMA picks from the resource's usage and the host-access flags.
const USAGE_AUTO: u32 = 7;
/// `VMA_MEMORY_USAGE_AUTO_PREFER_DEVICE`.
const USAGE_AUTO_PREFER_DEVICE: u32 = 8;

/// `VMA_ALLOCATION_CREATE_DEDICATED_MEMORY_BIT`.
pub const ALLOC_DEDICATED: u32 = 0x0000_0001;
/// `VMA_ALLOCATION_CREATE_MAPPED_BIT`.
pub const ALLOC_MAPPED: u32 = 0x0000_0004;
/// `VMA_ALLOCATION_CREATE_HOST_ACCESS_SEQUENTIAL_WRITE_BIT`.
pub const ALLOC_HOST_SEQUENTIAL_WRITE: u32 = 0x0000_0400;
/// `VMA_ALLOCATION_CREATE_HOST_ACCESS_RANDOM_BIT`.
pub const ALLOC_HOST_RANDOM: u32 = 0x0000_0800;
/// `VMA_ALLOCATION_CREATE_STRATEGY_MIN_MEMORY_BIT`.
pub const ALLOC_STRATEGY_MIN_MEMORY: u32 = 0x0001_0000;

/// `VMA_POOL_CREATE_LINEAR_ALGORITHM_BIT`.
const POOL_LINEAR_ALGORITHM: u32 = 0x0000_0004;

/// `VMA_VIRTUAL_ALLOCATION_CREATE_STRATEGY_MIN_MEMORY_BIT`.
const VIRTUAL_STRATEGY_MIN_MEMORY: u32 = 0x0001_0000;

// ---- VMA structs ----

/// `VmaVulkanFunctions`. The members ash's 1.0 tables hold are filled from them; the 1.1/KHR members stay null
/// and VMA resolves them through the two proc-addr members itself (ash would hand a panicking stub for one the
/// device lacks, which VMA cannot tell from a real function).
#[repr(C)]
struct VmaVulkanFunctions {
    get_instance_proc_addr: Option<vk::PFN_vkGetInstanceProcAddr>,
    get_device_proc_addr: Option<vk::PFN_vkGetDeviceProcAddr>,
    get_physical_device_properties: Option<vk::PFN_vkGetPhysicalDeviceProperties>,
    get_physical_device_memory_properties: Option<vk::PFN_vkGetPhysicalDeviceMemoryProperties>,
    allocate_memory: Option<vk::PFN_vkAllocateMemory>,
    free_memory: Option<vk::PFN_vkFreeMemory>,
    map_memory: Option<vk::PFN_vkMapMemory>,
    unmap_memory: Option<vk::PFN_vkUnmapMemory>,
    flush_mapped_memory_ranges: Option<vk::PFN_vkFlushMappedMemoryRanges>,
    invalidate_mapped_memory_ranges: Option<vk::PFN_vkInvalidateMappedMemoryRanges>,
    bind_buffer_memory: Option<vk::PFN_vkBindBufferMemory>,
    bind_image_memory: Option<vk::PFN_vkBindImageMemory>,
    get_buffer_memory_requirements: Option<vk::PFN_vkGetBufferMemoryRequirements>,
    get_image_memory_requirements: Option<vk::PFN_vkGetImageMemoryRequirements>,
    create_buffer: Option<vk::PFN_vkCreateBuffer>,
    destroy_buffer: Option<vk::PFN_vkDestroyBuffer>,
    create_image: Option<vk::PFN_vkCreateImage>,
    destroy_image: Option<vk::PFN_vkDestroyImage>,
    cmd_copy_buffer: Option<vk::PFN_vkCmdCopyBuffer>,
    /// `vkGetBufferMemoryRequirements2KHR` … `vkGetPhysicalDeviceProperties2KHR`, in header order; VMA fetches
    /// each one it needs when null.
    dynamic: [*const c_void; 9],
}

/// `VmaAllocatorCreateInfo`.
#[repr(C)]
struct VmaAllocatorCreateInfo {
    flags: u32,
    physical_device: vk::PhysicalDevice,
    device: vk::Device,
    preferred_large_heap_block_size: vk::DeviceSize,
    p_allocation_callbacks: *const c_void,
    p_device_memory_callbacks: *const c_void,
    p_heap_size_limit: *const vk::DeviceSize,
    p_vulkan_functions: *const VmaVulkanFunctions,
    instance: vk::Instance,
    vulkan_api_version: u32,
    p_type_external_memory_handle_types: *const c_void,
}

/// `VmaStatistics`.
#[repr(C)]
#[derive(Clone, Copy)]
struct VmaStatistics {
    block_count: u32,
    allocation_count: u32,
    block_bytes: vk::DeviceSize,
    allocation_bytes: vk::DeviceSize,
}

impl VmaStatistics {
    const ZERO: Self = Self { block_count: 0, allocation_count: 0, block_bytes: 0, allocation_bytes: 0 };

    fn totals(&self) -> Totals {
        Totals {
            block_count: self.block_count,
            allocation_count: self.allocation_count,
            block_bytes: self.block_bytes,
            allocation_bytes: self.allocation_bytes,
        }
    }
}

/// `VmaDetailedStatistics`.
#[repr(C)]
#[derive(Clone, Copy)]
struct VmaDetailedStatistics {
    statistics: VmaStatistics,
    unused_range_count: u32,
    allocation_size_min: vk::DeviceSize,
    allocation_size_max: vk::DeviceSize,
    unused_range_size_min: vk::DeviceSize,
    unused_range_size_max: vk::DeviceSize,
}

impl VmaDetailedStatistics {
    const ZERO: Self = Self {
        statistics: VmaStatistics::ZERO,
        unused_range_count: 0,
        allocation_size_min: 0,
        allocation_size_max: 0,
        unused_range_size_min: 0,
        unused_range_size_max: 0,
    };
}

/// `VmaTotalStatistics`.
#[repr(C)]
struct VmaTotalStatistics {
    memory_type: [VmaDetailedStatistics; vk::MAX_MEMORY_TYPES],
    memory_heap: [VmaDetailedStatistics; vk::MAX_MEMORY_HEAPS],
    total: VmaDetailedStatistics,
}

/// `VmaBudget`.
#[repr(C)]
#[derive(Clone, Copy)]
struct VmaBudget {
    statistics: VmaStatistics,
    usage: vk::DeviceSize,
    budget: vk::DeviceSize,
}

/// `VmaAllocationCreateInfo`.
#[repr(C)]
struct VmaAllocationCreateInfo {
    flags: u32,
    usage: u32,
    required_flags: vk::MemoryPropertyFlags,
    preferred_flags: vk::MemoryPropertyFlags,
    memory_type_bits: u32,
    pool: *mut c_void,
    p_user_data: *mut c_void,
    priority: f32,
    min_alignment: vk::DeviceSize,
}

/// `VmaPoolCreateInfo`.
#[repr(C)]
struct VmaPoolCreateInfo {
    memory_type_index: u32,
    flags: u32,
    block_size: vk::DeviceSize,
    min_block_count: usize,
    max_block_count: usize,
    priority: f32,
    min_allocation_alignment: vk::DeviceSize,
    p_memory_allocate_next: *mut c_void,
}

/// `VmaAllocationInfo`.
#[repr(C)]
struct VmaAllocationInfo {
    memory_type: u32,
    device_memory: vk::DeviceMemory,
    offset: vk::DeviceSize,
    size: vk::DeviceSize,
    p_mapped_data: *mut c_void,
    p_user_data: *mut c_void,
    p_name: *const c_char,
}

impl VmaAllocationInfo {
    const fn zero() -> Self {
        Self {
            memory_type: 0,
            device_memory: vk::DeviceMemory::null(),
            offset: 0,
            size: 0,
            p_mapped_data: ptr::null_mut(),
            p_user_data: ptr::null_mut(),
            p_name: ptr::null(),
        }
    }

    fn info(&self) -> AllocInfo {
        AllocInfo {
            memory_type: self.memory_type,
            memory: self.device_memory,
            offset: self.offset,
            size: self.size,
            mapped: self.p_mapped_data.cast(),
        }
    }
}

/// `VmaVirtualBlockCreateInfo`.
#[repr(C)]
struct VmaVirtualBlockCreateInfo {
    size: vk::DeviceSize,
    flags: u32,
    p_allocation_callbacks: *const c_void,
}

/// `VmaVirtualAllocationCreateInfo`.
#[repr(C)]
struct VmaVirtualAllocationCreateInfo {
    size: vk::DeviceSize,
    alignment: vk::DeviceSize,
    flags: u32,
    p_user_data: *mut c_void,
}

#[cfg(target_pointer_width = "64")]
const _: () = {
    use core::mem::{offset_of, size_of};
    assert!(size_of::<VmaVulkanFunctions>() == 28 * 8);
    assert!(offset_of!(VmaVulkanFunctions, cmd_copy_buffer) == 18 * 8);
    assert!(offset_of!(VmaVulkanFunctions, dynamic) == 19 * 8);
    assert!(size_of::<VmaAllocatorCreateInfo>() == 88);
    assert!(offset_of!(VmaAllocatorCreateInfo, physical_device) == 8);
    assert!(offset_of!(VmaAllocatorCreateInfo, device) == 16);
    assert!(offset_of!(VmaAllocatorCreateInfo, preferred_large_heap_block_size) == 24);
    assert!(offset_of!(VmaAllocatorCreateInfo, p_allocation_callbacks) == 32);
    assert!(offset_of!(VmaAllocatorCreateInfo, p_device_memory_callbacks) == 40);
    assert!(offset_of!(VmaAllocatorCreateInfo, p_heap_size_limit) == 48);
    assert!(offset_of!(VmaAllocatorCreateInfo, p_vulkan_functions) == 56);
    assert!(offset_of!(VmaAllocatorCreateInfo, instance) == 64);
    assert!(offset_of!(VmaAllocatorCreateInfo, vulkan_api_version) == 72);
    assert!(offset_of!(VmaAllocatorCreateInfo, p_type_external_memory_handle_types) == 80);
    assert!(size_of::<VmaStatistics>() == 24);
    assert!(offset_of!(VmaStatistics, block_bytes) == 8);
    assert!(offset_of!(VmaStatistics, allocation_bytes) == 16);
    assert!(size_of::<VmaDetailedStatistics>() == 64);
    assert!(offset_of!(VmaDetailedStatistics, unused_range_count) == 24);
    assert!(offset_of!(VmaDetailedStatistics, allocation_size_min) == 32);
    assert!(offset_of!(VmaDetailedStatistics, unused_range_size_max) == 56);
    assert!(size_of::<VmaTotalStatistics>() == 64 * (32 + 16 + 1));
    assert!(offset_of!(VmaTotalStatistics, memory_heap) == 64 * 32);
    assert!(offset_of!(VmaTotalStatistics, total) == 64 * 48);
    assert!(size_of::<VmaBudget>() == 40);
    assert!(offset_of!(VmaBudget, usage) == 24);
    assert!(offset_of!(VmaBudget, budget) == 32);
    assert!(size_of::<VmaAllocationCreateInfo>() == 56);
    assert!(offset_of!(VmaAllocationCreateInfo, usage) == 4);
    assert!(offset_of!(VmaAllocationCreateInfo, required_flags) == 8);
    assert!(offset_of!(VmaAllocationCreateInfo, preferred_flags) == 12);
    assert!(offset_of!(VmaAllocationCreateInfo, memory_type_bits) == 16);
    assert!(offset_of!(VmaAllocationCreateInfo, pool) == 24);
    assert!(offset_of!(VmaAllocationCreateInfo, p_user_data) == 32);
    assert!(offset_of!(VmaAllocationCreateInfo, priority) == 40);
    assert!(offset_of!(VmaAllocationCreateInfo, min_alignment) == 48);
    assert!(size_of::<VmaPoolCreateInfo>() == 56);
    assert!(offset_of!(VmaPoolCreateInfo, flags) == 4);
    assert!(offset_of!(VmaPoolCreateInfo, block_size) == 8);
    assert!(offset_of!(VmaPoolCreateInfo, min_block_count) == 16);
    assert!(offset_of!(VmaPoolCreateInfo, max_block_count) == 24);
    assert!(offset_of!(VmaPoolCreateInfo, priority) == 32);
    assert!(offset_of!(VmaPoolCreateInfo, min_allocation_alignment) == 40);
    assert!(offset_of!(VmaPoolCreateInfo, p_memory_allocate_next) == 48);
    assert!(size_of::<VmaAllocationInfo>() == 56);
    assert!(offset_of!(VmaAllocationInfo, device_memory) == 8);
    assert!(offset_of!(VmaAllocationInfo, offset) == 16);
    assert!(offset_of!(VmaAllocationInfo, size) == 24);
    assert!(offset_of!(VmaAllocationInfo, p_mapped_data) == 32);
    assert!(offset_of!(VmaAllocationInfo, p_user_data) == 40);
    assert!(offset_of!(VmaAllocationInfo, p_name) == 48);
    assert!(size_of::<VmaVirtualBlockCreateInfo>() == 24);
    assert!(offset_of!(VmaVirtualBlockCreateInfo, flags) == 8);
    assert!(offset_of!(VmaVirtualBlockCreateInfo, p_allocation_callbacks) == 16);
    assert!(size_of::<VmaVirtualAllocationCreateInfo>() == 32);
    assert!(offset_of!(VmaVirtualAllocationCreateInfo, alignment) == 8);
    assert!(offset_of!(VmaVirtualAllocationCreateInfo, flags) == 16);
    assert!(offset_of!(VmaVirtualAllocationCreateInfo, p_user_data) == 24);
    // the out-structs this file mirrors as its own safe types keep Vulkan's sizes
    assert!(size_of::<vk::MemoryRequirements>() == 24);
    assert!(size_of::<vk::PhysicalDeviceMemoryProperties>() == 520);
};

/// VMA's C entry points, resolved once from the staged library.
#[derive(Clone, Copy)]
pub struct VmaFns {
    pub(crate) create_allocator: unsafe extern "C" fn(*const c_void, *mut *mut c_void) -> vk::Result,
    pub(crate) destroy_allocator: unsafe extern "C" fn(*mut c_void),
    pub(crate) create_buffer: unsafe extern "C" fn(
        *mut c_void,
        *const vk::BufferCreateInfo<'static>,
        *const c_void,
        *mut vk::Buffer,
        *mut *mut c_void,
        *mut c_void,
    ) -> vk::Result,
    pub(crate) destroy_buffer: unsafe extern "C" fn(*mut c_void, vk::Buffer, *mut c_void),
    pub(crate) create_image: unsafe extern "C" fn(
        *mut c_void,
        *const vk::ImageCreateInfo<'static>,
        *const c_void,
        *mut vk::Image,
        *mut *mut c_void,
        *mut c_void,
    ) -> vk::Result,
    pub(crate) destroy_image: unsafe extern "C" fn(*mut c_void, vk::Image, *mut c_void),
    pub(crate) allocate_memory: unsafe extern "C" fn(
        *mut c_void,
        *const vk::MemoryRequirements,
        *const c_void,
        *mut *mut c_void,
        *mut c_void,
    ) -> vk::Result,
    pub(crate) free_memory: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub(crate) bind_image_memory: unsafe extern "C" fn(*mut c_void, *mut c_void, vk::Image) -> vk::Result,
    pub(crate) get_allocation_info: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    pub(crate) set_allocation_name: unsafe extern "C" fn(*mut c_void, *mut c_void, *const core::ffi::c_char),
    pub(crate) copy_memory_to_allocation:
        unsafe extern "C" fn(*mut c_void, *const c_void, *mut c_void, vk::DeviceSize, vk::DeviceSize) -> vk::Result,
    pub(crate) copy_allocation_to_memory:
        unsafe extern "C" fn(*mut c_void, *mut c_void, vk::DeviceSize, *mut c_void, vk::DeviceSize) -> vk::Result,
    pub(crate) get_heap_budgets: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub(crate) calculate_statistics: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub(crate) get_memory_properties:
        unsafe extern "C" fn(*mut c_void, *mut *const vk::PhysicalDeviceMemoryProperties),
    pub(crate) set_current_frame_index: unsafe extern "C" fn(*mut c_void, u32),
    pub(crate) create_pool: unsafe extern "C" fn(*mut c_void, *const c_void, *mut *mut c_void) -> vk::Result,
    pub(crate) destroy_pool: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub(crate) get_pool_statistics: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    pub(crate) find_memory_type_index_for_buffer_info: unsafe extern "C" fn(
        *mut c_void,
        *const vk::BufferCreateInfo<'static>,
        *const c_void,
        *mut u32,
    ) -> vk::Result,
    pub(crate) create_virtual_block: unsafe extern "C" fn(*const c_void, *mut *mut c_void) -> vk::Result,
    pub(crate) destroy_virtual_block: unsafe extern "C" fn(*mut c_void),
    pub(crate) clear_virtual_block: unsafe extern "C" fn(*mut c_void),
    pub(crate) virtual_allocate:
        unsafe extern "C" fn(*mut c_void, *const c_void, *mut *mut c_void, *mut vk::DeviceSize) -> vk::Result,
    pub(crate) virtual_free: unsafe extern "C" fn(*mut c_void, *mut c_void),
    pub(crate) get_virtual_block_statistics: unsafe extern "C" fn(*mut c_void, *mut c_void),
}

impl VmaFns {
    /// Opens `folder`'s staged VMA by absolute path and resolves every entry point; `None` with `why` naming the
    /// library and the OS's reason, or the first missing export. Game thread, from `Toolchain::load`.
    pub fn load(folder: &str, why: &mut LineBuf) -> Option<VmaFns> {
        let mut path = alloc::string::String::with_capacity(folder.len() + 1 + VMA_LIBRARY.len());
        super::shaderc::join_path(&mut path, folder, VMA_LIBRARY);
        let Some(lib) = Library::open(&path) else {
            let _ = write!(why, "VMA library '{VMA_LIBRARY}' could not be loaded");
            let mut os = LineBuf::new();
            Library::last_error(&mut os);
            if !os.as_str().is_empty() {
                let _ = write!(why, ": {}", os.as_str());
            }
            return None;
        };
        Self::resolve(&lib, why)
    }

    fn resolve(lib: &Library, why: &mut LineBuf) -> Option<VmaFns> {
        macro_rules! export {
            ($name:literal) => {
                match lib.sym($name) {
                    // SAFETY: `$name` is the VMA C export of that name, the field it lands in is declared with
                    // its vk_mem_alloc.h prototype (C ABI), and the library is never closed, so the pointer is
                    // valid for the session. A data pointer and a function pointer have one size here.
                    Some(p) => unsafe { core::mem::transmute::<*mut c_void, _>(p.as_ptr()) },
                    None => {
                        let _ = write!(why, "VMA library '{VMA_LIBRARY}' has no export '{}'", $name.to_string_lossy());
                        return None;
                    }
                }
            };
        }
        Some(VmaFns {
            create_allocator: export!(c"vmaCreateAllocator"),
            destroy_allocator: export!(c"vmaDestroyAllocator"),
            create_buffer: export!(c"vmaCreateBuffer"),
            destroy_buffer: export!(c"vmaDestroyBuffer"),
            create_image: export!(c"vmaCreateImage"),
            destroy_image: export!(c"vmaDestroyImage"),
            allocate_memory: export!(c"vmaAllocateMemory"),
            free_memory: export!(c"vmaFreeMemory"),
            bind_image_memory: export!(c"vmaBindImageMemory"),
            get_allocation_info: export!(c"vmaGetAllocationInfo"),
            set_allocation_name: export!(c"vmaSetAllocationName"),
            copy_memory_to_allocation: export!(c"vmaCopyMemoryToAllocation"),
            copy_allocation_to_memory: export!(c"vmaCopyAllocationToMemory"),
            get_heap_budgets: export!(c"vmaGetHeapBudgets"),
            calculate_statistics: export!(c"vmaCalculateStatistics"),
            get_memory_properties: export!(c"vmaGetMemoryProperties"),
            set_current_frame_index: export!(c"vmaSetCurrentFrameIndex"),
            create_pool: export!(c"vmaCreatePool"),
            destroy_pool: export!(c"vmaDestroyPool"),
            get_pool_statistics: export!(c"vmaGetPoolStatistics"),
            find_memory_type_index_for_buffer_info: export!(c"vmaFindMemoryTypeIndexForBufferInfo"),
            create_virtual_block: export!(c"vmaCreateVirtualBlock"),
            destroy_virtual_block: export!(c"vmaDestroyVirtualBlock"),
            clear_virtual_block: export!(c"vmaClearVirtualBlock"),
            virtual_allocate: export!(c"vmaVirtualAllocate"),
            virtual_free: export!(c"vmaVirtualFree"),
            get_virtual_block_statistics: export!(c"vmaGetVirtualBlockStatistics"),
        })
    }
}

/// Where an allocation should live and how (a safe summary of `VmaAllocationCreateInfo`).
///
/// The `VmaMemoryUsage` is derived: a custom pool takes `UNKNOWN` (the pool fixes the type); host-access flags
/// take `AUTO` (host buffers, the staging pool); every other buffer and image takes `AUTO_PREFER_DEVICE` (the
/// residency retries add `required` device-local on top); bare memory ([`Allocator::allocate`]) always takes
/// `UNKNOWN`, the only usage `vmaAllocateMemory` accepts without a resource (an alias group's memory).
#[derive(Clone, Copy, Debug, Default)]
pub struct MemoryUse {
    /// Properties the memory type must have.
    pub required: vk::MemoryPropertyFlags,
    /// Properties preferred when several types qualify.
    pub preferred: vk::MemoryPropertyFlags,
    /// `VmaAllocationCreateFlags` bits (mapped, host access, dedicated, within budget, strategy).
    pub flags: u32,
    /// `VK_EXT_memory_priority` priority in 0..=1 (0.5 default).
    pub priority: f32,
    /// A custom pool, or none for the default pools.
    pub pool: Option<Pool>,
}

/// The `VmaMemoryUsage` a buffer or image create takes for `mem` (see [`MemoryUse`]).
fn resource_usage(mem: &MemoryUse) -> u32 {
    if mem.pool.is_some() {
        USAGE_UNKNOWN
    } else if mem.flags & (ALLOC_HOST_SEQUENTIAL_WRITE | ALLOC_HOST_RANDOM) != 0 {
        USAGE_AUTO
    } else {
        USAGE_AUTO_PREFER_DEVICE
    }
}

/// `mem` as VMA's create info, with `usage`.
fn create_info(mem: &MemoryUse, usage: u32) -> VmaAllocationCreateInfo {
    VmaAllocationCreateInfo {
        flags: mem.flags,
        usage,
        required_flags: mem.required,
        preferred_flags: mem.preferred,
        memory_type_bits: 0,
        pool: mem.pool.map_or(ptr::null_mut(), |p| p.0.as_ptr()),
        p_user_data: ptr::null_mut(),
        priority: mem.priority,
        min_alignment: 0,
    }
}

/// What VMA placed: the memory, where in it, and the host pointer when mapped.
#[derive(Clone, Copy, Debug)]
pub struct AllocInfo {
    pub memory_type: u32,
    pub memory: vk::DeviceMemory,
    pub offset: vk::DeviceSize,
    pub size: vk::DeviceSize,
    /// Persistently mapped host address, or null.
    pub mapped: *mut u8,
}

/// One heap's usage and budget (`VmaBudget`).
#[derive(Clone, Copy, Debug, Default)]
pub struct HeapBudget {
    pub block_bytes: u64,
    pub allocation_bytes: u64,
    pub usage: u64,
    pub budget: u64,
}

/// Totals over every allocation (`VmaTotalStatistics.total`'s `VmaStatistics`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Totals {
    pub block_count: u32,
    pub allocation_count: u32,
    pub block_bytes: u64,
    pub allocation_bytes: u64,
}

/// A VMA allocation. Plain data: whoever stored it frees it exactly once (`Allocator::free` or the matching
/// destroy), after the retire queue says the GPU is done with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allocation(pub(crate) NonNull<c_void>);

// SAFETY: a VmaAllocation is an opaque handle VMA lets any thread pass back to an internally synchronized allocator.
unsafe impl Send for Allocation {}

/// A custom VMA pool (the upload blocks' and readback's own pools).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pool(pub(crate) NonNull<c_void>);

// SAFETY: as `Allocation`.
unsafe impl Send for Pool {}

/// The device's VMA allocator. Created at device open (`device::open`) through [`Allocator::create`], destroyed
/// at teardown after every allocation was freed.
pub struct Allocator {
    pub(crate) raw: NonNull<c_void>,
    pub(crate) fns: &'static VmaFns,
}

// SAFETY: VMA allocators are internally synchronized (see the module's thread contract).
unsafe impl Send for Allocator {}
// SAFETY: as above.
unsafe impl Sync for Allocator {}

/// What [`Allocator::create`] needs from the opened device.
pub struct AllocatorDesc<'a> {
    pub instance: &'a ash::Instance,
    pub phys: vk::PhysicalDevice,
    pub device: &'a ash::Device,
    pub api_version: u32,
    /// Per-heap `pHeapSizeLimit` (`vk::WHOLE_SIZE` = none), from `cx_core` `vk_compute_heap_limits`. Empty = no
    /// limits (`pHeapSizeLimit` stays null).
    pub heap_limits: &'a [vk::DeviceSize],
    /// `VK_EXT_memory_budget` and `VK_EXT_memory_priority` enabled.
    pub memory_budget: bool,
    pub memory_priority: bool,
}

/// `AllocatorDesc::heap_limits` as the array VMA reads: VMA indexes `pHeapSizeLimit` by every heap the device
/// has, so a shorter slice is padded with "no limit" and `None` stands for a null pointer.
fn heap_limit_array(limits: &[vk::DeviceSize]) -> Option<[vk::DeviceSize; vk::MAX_MEMORY_HEAPS]> {
    if limits.is_empty() {
        return None;
    }
    let mut out = [vk::WHOLE_SIZE; vk::MAX_MEMORY_HEAPS];
    for (o, l) in out.iter_mut().zip(limits) {
        *o = *l;
    }
    Some(out)
}

/// The allocator-create flags.
fn allocator_flags(memory_budget: bool, memory_priority: bool) -> u32 {
    (if memory_budget { ALLOCATOR_EXT_MEMORY_BUDGET } else { 0 })
        | (if memory_priority { ALLOCATOR_EXT_MEMORY_PRIORITY } else { 0 })
}

impl Allocator {
    /// Creates the allocator, giving VMA the device's own function pointers (`VmaVulkanFunctions` from
    /// `get_instance_proc_addr`/`get_device_proc_addr` and ash's 1.0 tables). Game thread, at open.
    /// `ERROR_INITIALIZATION_FAILED` when the toolchain has no loader (no instance could exist then).
    pub fn create(fns: &'static VmaFns, desc: &AllocatorDesc<'_>) -> Result<Allocator, vk::Result> {
        let entry = &Toolchain::get().and_then(|t| t.vulkan.as_ref()).ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?.entry;
        let inst = desc.instance.fp_v1_0();
        let dev = desc.device.fp_v1_0();
        let functions = VmaVulkanFunctions {
            get_instance_proc_addr: Some(entry.static_fn().get_instance_proc_addr),
            get_device_proc_addr: Some(inst.get_device_proc_addr),
            get_physical_device_properties: Some(inst.get_physical_device_properties),
            get_physical_device_memory_properties: Some(inst.get_physical_device_memory_properties),
            allocate_memory: Some(dev.allocate_memory),
            free_memory: Some(dev.free_memory),
            map_memory: Some(dev.map_memory),
            unmap_memory: Some(dev.unmap_memory),
            flush_mapped_memory_ranges: Some(dev.flush_mapped_memory_ranges),
            invalidate_mapped_memory_ranges: Some(dev.invalidate_mapped_memory_ranges),
            bind_buffer_memory: Some(dev.bind_buffer_memory),
            bind_image_memory: Some(dev.bind_image_memory),
            get_buffer_memory_requirements: Some(dev.get_buffer_memory_requirements),
            get_image_memory_requirements: Some(dev.get_image_memory_requirements),
            create_buffer: Some(dev.create_buffer),
            destroy_buffer: Some(dev.destroy_buffer),
            create_image: Some(dev.create_image),
            destroy_image: Some(dev.destroy_image),
            cmd_copy_buffer: Some(dev.cmd_copy_buffer),
            dynamic: [ptr::null(); 9],
        };
        let limits = heap_limit_array(desc.heap_limits);
        let ci = VmaAllocatorCreateInfo {
            flags: allocator_flags(desc.memory_budget, desc.memory_priority),
            physical_device: desc.phys,
            device: desc.device.handle(),
            preferred_large_heap_block_size: 0,
            p_allocation_callbacks: ptr::null(),
            p_device_memory_callbacks: ptr::null(),
            p_heap_size_limit: limits.as_ref().map_or(ptr::null(), |l| l.as_ptr()),
            p_vulkan_functions: &functions,
            instance: desc.instance.handle(),
            vulkan_api_version: desc.api_version,
            p_type_external_memory_handle_types: ptr::null(),
        };
        let mut raw: *mut c_void = ptr::null_mut();
        // SAFETY: `ci`, `functions` and `limits` (16 entries, as many as VMA can index) live on this frame for
        // the whole call; VMA copies what it keeps. The handles are the live instance, device and physical
        // device the caller opened.
        let r = unsafe { (fns.create_allocator)((&raw const ci).cast(), &mut raw) };
        if r != vk::Result::SUCCESS {
            return Err(r);
        }
        let raw = NonNull::new(raw).ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?;
        Ok(Allocator { raw, fns })
    }

    /// Destroys the allocator. Precondition: every allocation and pool is gone, and nothing uses it after.
    pub fn destroy(&self) {
        // SAFETY: a live allocator from `create`; the caller's precondition says nothing uses it after.
        unsafe { (self.fns.destroy_allocator)(self.raw.as_ptr()) }
    }

    /// A buffer bound to new memory.
    pub fn create_buffer(
        &self,
        info: &vk::BufferCreateInfo<'_>,
        mem: &MemoryUse,
    ) -> Result<(vk::Buffer, Allocation, AllocInfo), vk::Result> {
        let aci = create_info(mem, resource_usage(mem));
        let mut buffer = vk::Buffer::null();
        let mut raw: *mut c_void = ptr::null_mut();
        let mut out = VmaAllocationInfo::zero();
        // SAFETY: every pointer is to a live local or the caller's borrowed create info (whose own `p_next`
        // chain the borrow keeps alive); VMA writes the three outs before returning and keeps none.
        let r = unsafe {
            (self.fns.create_buffer)(
                self.raw.as_ptr(),
                ptr::from_ref(info).cast(),
                (&raw const aci).cast(),
                &mut buffer,
                &mut raw,
                (&raw mut out).cast(),
            )
        };
        if r != vk::Result::SUCCESS {
            return Err(r);
        }
        let a = NonNull::new(raw).ok_or(vk::Result::ERROR_UNKNOWN)?;
        Ok((buffer, Allocation(a), out.info()))
    }

    /// An image bound to new memory.
    pub fn create_image(
        &self,
        info: &vk::ImageCreateInfo<'_>,
        mem: &MemoryUse,
    ) -> Result<(vk::Image, Allocation, AllocInfo), vk::Result> {
        let aci = create_info(mem, resource_usage(mem));
        let mut image = vk::Image::null();
        let mut raw: *mut c_void = ptr::null_mut();
        let mut out = VmaAllocationInfo::zero();
        // SAFETY: as `create_buffer`.
        let r = unsafe {
            (self.fns.create_image)(
                self.raw.as_ptr(),
                ptr::from_ref(info).cast(),
                (&raw const aci).cast(),
                &mut image,
                &mut raw,
                (&raw mut out).cast(),
            )
        };
        if r != vk::Result::SUCCESS {
            return Err(r);
        }
        let a = NonNull::new(raw).ok_or(vk::Result::ERROR_UNKNOWN)?;
        Ok((image, Allocation(a), out.info()))
    }

    /// Bare memory for `reqs` (an alias group's shared memory). Usage is always `UNKNOWN`: `mem`'s flags alone
    /// choose the type.
    pub fn allocate(&self, reqs: &vk::MemoryRequirements, mem: &MemoryUse) -> Result<(Allocation, AllocInfo), vk::Result> {
        let aci = create_info(mem, USAGE_UNKNOWN);
        let mut raw: *mut c_void = ptr::null_mut();
        let mut out = VmaAllocationInfo::zero();
        // SAFETY: every pointer is to a live local or the caller's borrow; VMA writes the outs and keeps none.
        let r = unsafe {
            (self.fns.allocate_memory)(
                self.raw.as_ptr(),
                ptr::from_ref(reqs),
                (&raw const aci).cast(),
                &mut raw,
                (&raw mut out).cast(),
            )
        };
        if r != vk::Result::SUCCESS {
            return Err(r);
        }
        let a = NonNull::new(raw).ok_or(vk::Result::ERROR_UNKNOWN)?;
        Ok((Allocation(a), out.info()))
    }

    /// Binds `image` to `a` at its offset (an alias member).
    pub fn bind_image(&self, a: Allocation, image: vk::Image) -> vk::Result {
        // SAFETY: `a` is a live allocation of this allocator and `image` a live, unbound image of its device
        // (the caller's ownership of both).
        unsafe { (self.fns.bind_image_memory)(self.raw.as_ptr(), a.0.as_ptr(), image) }
    }

    /// Destroys a buffer and frees its memory.
    pub fn destroy_buffer(&self, buffer: vk::Buffer, a: Allocation) {
        // SAFETY: the pair came from `create_buffer` and is freed once, after the GPU finished with it (the
        // caller's retire queue).
        unsafe { (self.fns.destroy_buffer)(self.raw.as_ptr(), buffer, a.0.as_ptr()) }
    }

    /// Destroys an image and frees its memory.
    pub fn destroy_image(&self, image: vk::Image, a: Allocation) {
        // SAFETY: as `destroy_buffer`, for a pair from `create_image`.
        unsafe { (self.fns.destroy_image)(self.raw.as_ptr(), image, a.0.as_ptr()) }
    }

    /// Frees bare memory from [`Allocator::allocate`].
    pub fn free(&self, a: Allocation) {
        // SAFETY: `a` came from `allocate` and is freed once (the caller's ownership).
        unsafe { (self.fns.free_memory)(self.raw.as_ptr(), a.0.as_ptr()) }
    }

    /// Where `a` lives now (VMA may have moved it between memory types only on a fresh allocation, never
    /// behind our back).
    pub fn info(&self, a: Allocation) -> AllocInfo {
        let mut out = VmaAllocationInfo::zero();
        // SAFETY: `a` is a live allocation of this allocator; VMA fills the local and keeps nothing.
        unsafe { (self.fns.get_allocation_info)(self.raw.as_ptr(), a.0.as_ptr(), (&raw mut out).cast()) };
        out.info()
    }

    /// Names an allocation for VMA's statistics dump.
    pub fn set_name(&self, a: Allocation, name: &CStr) {
        // SAFETY: `a` is live; `name` is a C string VMA copies before returning.
        unsafe { (self.fns.set_allocation_name)(self.raw.as_ptr(), a.0.as_ptr(), name.as_ptr()) }
    }

    /// Copies host bytes into a host-visible allocation at `offset` (VMA maps, copies, flushes when
    /// non-coherent, unmaps). `ERROR_MEMORY_MAP_FAILED` when the range leaves the allocation.
    pub fn write(&self, a: Allocation, offset: vk::DeviceSize, src: &[u8]) -> vk::Result {
        if !in_range(offset, src.len(), self.info(a).size) {
            return vk::Result::ERROR_MEMORY_MAP_FAILED;
        }
        if src.is_empty() {
            return vk::Result::SUCCESS;
        }
        // SAFETY: `src` is readable for its length; the range was checked against the allocation's size, and
        // VMA refuses (does not fault) an allocation that is not host-visible.
        unsafe {
            (self.fns.copy_memory_to_allocation)(self.raw.as_ptr(), src.as_ptr().cast(), a.0.as_ptr(), offset, src.len() as u64)
        }
    }

    /// Copies a host-visible allocation's bytes out from `offset`, invalidating first when non-coherent.
    /// `ERROR_MEMORY_MAP_FAILED` when the range leaves the allocation.
    pub fn read(&self, a: Allocation, offset: vk::DeviceSize, dst: &mut [u8]) -> vk::Result {
        if !in_range(offset, dst.len(), self.info(a).size) {
            return vk::Result::ERROR_MEMORY_MAP_FAILED;
        }
        if dst.is_empty() {
            return vk::Result::SUCCESS;
        }
        // SAFETY: `dst` is writable for its length and borrowed exclusively; the range was checked as `write`.
        unsafe {
            (self.fns.copy_allocation_to_memory)(self.raw.as_ptr(), a.0.as_ptr(), offset, dst.as_mut_ptr().cast(), dst.len() as u64)
        }
    }

    /// Per-heap usage and budget into `out` (one per memory heap); returns the heap count.
    pub fn budgets(&self, out: &mut [HeapBudget; vk::MAX_MEMORY_HEAPS]) -> usize {
        let heaps = (self.memory_properties().memory_heap_count as usize).min(vk::MAX_MEMORY_HEAPS);
        let mut raw = [VmaBudget { statistics: VmaStatistics::ZERO, usage: 0, budget: 0 }; vk::MAX_MEMORY_HEAPS];
        // SAFETY: VMA writes one `VmaBudget` per heap the device has, at most `VK_MAX_MEMORY_HEAPS`, which is
        // the local array's length.
        unsafe { (self.fns.get_heap_budgets)(self.raw.as_ptr(), raw.as_mut_ptr().cast()) };
        for (o, b) in out.iter_mut().zip(&raw).take(heaps) {
            *o = HeapBudget {
                block_bytes: b.statistics.block_bytes,
                allocation_bytes: b.statistics.allocation_bytes,
                usage: b.usage,
                budget: b.budget,
            };
        }
        heaps
    }

    /// Totals over every allocation.
    pub fn totals(&self) -> Totals {
        let mut s = VmaTotalStatistics {
            memory_type: [VmaDetailedStatistics::ZERO; vk::MAX_MEMORY_TYPES],
            memory_heap: [VmaDetailedStatistics::ZERO; vk::MAX_MEMORY_HEAPS],
            total: VmaDetailedStatistics::ZERO,
        };
        // SAFETY: VMA fills the whole local `VmaTotalStatistics` (layout asserted above) and keeps nothing.
        unsafe { (self.fns.calculate_statistics)(self.raw.as_ptr(), (&raw mut s).cast()) };
        s.total.statistics.totals()
    }

    /// The device's memory types and heaps as VMA read them.
    pub fn memory_properties(&self) -> vk::PhysicalDeviceMemoryProperties {
        let mut p: *const vk::PhysicalDeviceMemoryProperties = ptr::null();
        // SAFETY: VMA stores a pointer to its own copy, which lives as long as the allocator.
        unsafe { (self.fns.get_memory_properties)(self.raw.as_ptr(), &mut p) };
        // SAFETY: non-null `p` points at the allocator's `VkPhysicalDeviceMemoryProperties`, read once here
        // while the allocator (borrowed by `self`) is alive.
        unsafe { p.as_ref() }.copied().unwrap_or_default()
    }

    /// Tells VMA a new frame began (budget refresh). Game thread, at frame end.
    pub fn set_frame_index(&self, index: u32) {
        // SAFETY: a live allocator; the call takes plain data.
        unsafe { (self.fns.set_current_frame_index)(self.raw.as_ptr(), index) }
    }

    /// A custom pool over the memory type `buffer_like` would pick for `mem`: the linear algorithm, blocks of
    /// `block_bytes`, one block kept, priority 0.
    pub fn create_pool(
        &self,
        buffer_like: &vk::BufferCreateInfo<'_>,
        mem: &MemoryUse,
        block_bytes: vk::DeviceSize,
    ) -> Result<Pool, vk::Result> {
        let aci = create_info(mem, resource_usage(mem));
        let mut memory_type_index = 0u32;
        // SAFETY: the create infos are live borrows/locals; VMA writes the index and keeps nothing.
        let r = unsafe {
            (self.fns.find_memory_type_index_for_buffer_info)(
                self.raw.as_ptr(),
                ptr::from_ref(buffer_like).cast(),
                (&raw const aci).cast(),
                &mut memory_type_index,
            )
        };
        if r != vk::Result::SUCCESS {
            return Err(r);
        }
        let pci = VmaPoolCreateInfo {
            memory_type_index,
            flags: POOL_LINEAR_ALGORITHM,
            block_size: block_bytes,
            min_block_count: 1,
            max_block_count: 0,
            priority: 0.0,
            min_allocation_alignment: 0,
            p_memory_allocate_next: ptr::null_mut(),
        };
        let mut raw: *mut c_void = ptr::null_mut();
        // SAFETY: `pci` is a live local VMA copies; it writes the pool handle.
        let r = unsafe { (self.fns.create_pool)(self.raw.as_ptr(), (&raw const pci).cast(), &mut raw) };
        if r != vk::Result::SUCCESS {
            return Err(r);
        }
        NonNull::new(raw).map(Pool).ok_or(vk::Result::ERROR_UNKNOWN)
    }

    /// Destroys a pool. Precondition: it holds no allocation.
    pub fn destroy_pool(&self, pool: Pool) {
        // SAFETY: `pool` came from `create_pool` and is destroyed once (the caller's ownership).
        unsafe { (self.fns.destroy_pool)(self.raw.as_ptr(), pool.0.as_ptr()) }
    }

    /// A pool's totals.
    pub fn pool_totals(&self, pool: Pool) -> Totals {
        let mut s = VmaStatistics::ZERO;
        // SAFETY: `pool` is a live pool of this allocator; VMA fills the local.
        unsafe { (self.fns.get_pool_statistics)(self.raw.as_ptr(), pool.0.as_ptr(), (&raw mut s).cast()) };
        s.totals()
    }
}

/// Does `[offset, offset + len)` lie inside an allocation of `size` bytes? Overflow-safe.
fn in_range(offset: u64, len: usize, size: u64) -> bool {
    offset <= size && (len as u64) <= size - offset
}

/// A CPU-only VMA virtual block (TLSF over `size` units; no device). The mesh arena's placement.
pub struct VirtualBlock {
    pub(crate) raw: NonNull<c_void>,
    pub(crate) fns: &'static VmaFns,
}

// SAFETY: the handle may move between threads; the thread contract forbids concurrent use of one block.
unsafe impl Send for VirtualBlock {}

/// One placement in a [`VirtualBlock`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualAlloc(pub(crate) NonNull<c_void>);

/// The virtual-allocate flags for a placement (best fit when `min_memory`).
fn virtual_flags(min_memory: bool) -> u32 {
    if min_memory { VIRTUAL_STRATEGY_MIN_MEMORY } else { 0 }
}

impl VirtualBlock {
    /// A block over `size` units, or `None` when VMA is not loaded (or `Toolchain::init` has not run), `size`
    /// is 0, or VMA refuses.
    pub fn create(size: u64) -> Option<VirtualBlock> {
        if size == 0 {
            return None;
        }
        let fns = Toolchain::get()?.vma.as_ref()?;
        let ci = VmaVirtualBlockCreateInfo { size, flags: 0, p_allocation_callbacks: ptr::null() };
        let mut raw: *mut c_void = ptr::null_mut();
        // SAFETY: `ci` is a live local VMA copies; it writes the block handle.
        let r = unsafe { (fns.create_virtual_block)((&raw const ci).cast(), &mut raw) };
        if r != vk::Result::SUCCESS {
            return None;
        }
        Some(VirtualBlock { raw: NonNull::new(raw)?, fns })
    }

    /// Places `size` units at `align` (0 or a power of two), best fit when `min_memory`
    /// (`STRATEGY_MIN_MEMORY`): the placement and its offset, or `None` when nothing fits or the request is one
    /// VMA would assert on (zero size, a non-power-of-two alignment).
    pub fn allocate(&mut self, size: u64, align: u64, min_memory: bool) -> Option<(VirtualAlloc, u64)> {
        if size == 0 || (align != 0 && !align.is_power_of_two()) {
            return None;
        }
        let ci = VmaVirtualAllocationCreateInfo {
            size,
            alignment: align,
            flags: virtual_flags(min_memory),
            p_user_data: ptr::null_mut(),
        };
        let mut raw: *mut c_void = ptr::null_mut();
        let mut offset: vk::DeviceSize = 0;
        // SAFETY: a live block used by this caller alone (`&mut self`); `ci` is a live local; VMA writes the
        // handle and offset.
        let r = unsafe { (self.fns.virtual_allocate)(self.raw.as_ptr(), (&raw const ci).cast(), &mut raw, &mut offset) };
        if r != vk::Result::SUCCESS {
            return None;
        }
        Some((VirtualAlloc(NonNull::new(raw)?), offset))
    }

    /// Gives a placement back. Precondition: it came from this block and is freed once.
    pub fn free(&mut self, a: VirtualAlloc) {
        // SAFETY: the caller's precondition; `&mut self` keeps the block to this caller.
        unsafe { (self.fns.virtual_free)(self.raw.as_ptr(), a.0.as_ptr()) }
    }

    /// Units the live placements occupy (VMA's own sum).
    pub fn used(&self) -> u64 {
        let mut s = VmaStatistics::ZERO;
        // SAFETY: a live block; one caller at a time (thread contract); VMA fills the local.
        unsafe { (self.fns.get_virtual_block_statistics)(self.raw.as_ptr(), (&raw mut s).cast()) };
        s.allocation_bytes
    }

    /// Destroys the block with every placement in it: the placements are cleared first, so VMA's leak check
    /// (an assert in a debug VMA) sees an empty block.
    pub fn destroy(self) {
        // SAFETY: a live block owned by value here; nothing uses it after (it is consumed).
        unsafe {
            (self.fns.clear_virtual_block)(self.raw.as_ptr());
            (self.fns.destroy_virtual_block)(self.raw.as_ptr());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool() -> Pool {
        Pool(NonNull::dangling())
    }

    #[test]
    fn usage_follows_the_csharp_call_sites() {
        let device = MemoryUse { priority: 0.5, ..MemoryUse::default() };
        assert_eq!(resource_usage(&device), USAGE_AUTO_PREFER_DEVICE);
        // a residency retry adds required device-local on top of the same usage
        let retry = MemoryUse { required: vk::MemoryPropertyFlags::DEVICE_LOCAL, ..device };
        assert_eq!(resource_usage(&retry), USAGE_AUTO_PREFER_DEVICE);
        let host = MemoryUse { flags: ALLOC_HOST_SEQUENTIAL_WRITE | ALLOC_MAPPED, ..MemoryUse::default() };
        assert_eq!(resource_usage(&host), USAGE_AUTO);
        let readback = MemoryUse { flags: ALLOC_HOST_RANDOM, ..MemoryUse::default() };
        assert_eq!(resource_usage(&readback), USAGE_AUTO);
        let pooled = MemoryUse { pool: Some(pool()), ..host };
        assert_eq!(resource_usage(&pooled), USAGE_UNKNOWN);
    }

    #[test]
    fn the_create_info_carries_every_field() {
        let m = MemoryUse {
            required: vk::MemoryPropertyFlags::DEVICE_LOCAL,
            preferred: vk::MemoryPropertyFlags::LAZILY_ALLOCATED,
            flags: ALLOC_DEDICATED,
            priority: 1.0,
            pool: Some(pool()),
        };
        let ci = create_info(&m, USAGE_UNKNOWN);
        assert_eq!(ci.flags, ALLOC_DEDICATED);
        assert_eq!(ci.usage, USAGE_UNKNOWN);
        assert_eq!(ci.required_flags, vk::MemoryPropertyFlags::DEVICE_LOCAL);
        assert_eq!(ci.preferred_flags, vk::MemoryPropertyFlags::LAZILY_ALLOCATED);
        assert_eq!(ci.memory_type_bits, 0);
        assert_eq!(ci.pool, pool().0.as_ptr());
        assert_eq!(ci.priority, 1.0);
        assert!(create_info(&MemoryUse::default(), USAGE_AUTO).pool.is_null());
    }

    #[test]
    fn heap_limits_pad_to_every_heap_and_empty_is_none() {
        assert!(heap_limit_array(&[]).is_none());
        let a = heap_limit_array(&[100, 200]).unwrap();
        assert_eq!(a[0], 100);
        assert_eq!(a[1], 200);
        assert!(a[2..].iter().all(|&l| l == vk::WHOLE_SIZE));
        let many = [7u64; 20];
        assert!(heap_limit_array(&many).unwrap().iter().all(|&l| l == 7));
    }

    #[test]
    fn allocator_flags_match_the_extensions() {
        assert_eq!(allocator_flags(false, false), 0);
        assert_eq!(allocator_flags(true, false), 0x8);
        assert_eq!(allocator_flags(false, true), 0x40);
        assert_eq!(allocator_flags(true, true), 0x48);
    }

    #[test]
    fn ranges_are_checked_without_overflow() {
        assert!(in_range(0, 0, 0));
        assert!(in_range(0, 16, 16));
        assert!(in_range(8, 8, 16));
        assert!(!in_range(8, 9, 16));
        assert!(!in_range(17, 0, 16));
        assert!(!in_range(u64::MAX, usize::MAX, 16));
    }

    #[test]
    fn best_fit_is_the_min_memory_strategy() {
        assert_eq!(virtual_flags(true), 0x10000);
        assert_eq!(virtual_flags(false), 0);
    }

    #[test]
    fn statistics_map_to_totals() {
        let s = VmaStatistics { block_count: 1, allocation_count: 2, block_bytes: 3, allocation_bytes: 4 };
        let t = s.totals();
        assert_eq!((t.block_count, t.allocation_count, t.block_bytes, t.allocation_bytes), (1, 2, 3, 4));
    }

    #[test]
    fn the_allocation_info_maps_every_field() {
        let mut raw = VmaAllocationInfo::zero();
        raw.memory_type = 3;
        raw.offset = 256;
        raw.size = 1024;
        let i = raw.info();
        assert_eq!((i.memory_type, i.offset, i.size), (3, 256, 1024));
        assert!(i.mapped.is_null());
    }

    /// Host state, not our code: a missing library is refused with its name.
    #[cfg(not(miri))]
    #[test]
    fn a_missing_library_names_itself() {
        #[cfg(windows)]
        let folder = "C:\\cx-no-such-folder";
        #[cfg(not(windows))]
        let folder = "/cx-no-such-folder";
        let mut why = LineBuf::new();
        assert!(VmaFns::load(folder, &mut why).is_none());
        assert!(why.as_str().starts_with("VMA library '"));
        assert!(why.as_str().contains(VMA_LIBRARY));
    }
}
