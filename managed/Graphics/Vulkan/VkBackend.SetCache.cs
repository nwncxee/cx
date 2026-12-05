using System;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    private readonly IntPtr _setsPool;

    private bool SetsStale => cxrs_vk_set_pool_stale(_setsPool) != 0;
    private void MarkSetsStale() => cxrs_vk_set_pool_mark_stale(_setsPool);

    /// <summary>Invalidate every cached descriptor set referencing buffer or image-view handle <paramref name="handle"/>.</summary>
    private void InvalidateObject(ulong handle)
    {
        if (handle != 0) cxrs_vk_set_pool_invalidate_object(_setsPool, handle);
    }

    /// <summary>Invalidate every cached descriptor set referencing sampler <paramref name="handle"/>.</summary>
    private void InvalidateSampler(ulong handle)
    {
        if (handle != 0) cxrs_vk_set_pool_invalidate_sampler(_setsPool, handle);
    }

    /// <summary>Invalidate every cached descriptor set referencing any live view belonging to an image.</summary>
    private void InvalidateImageViews(VkImageView view, VkImageView[]? mips, VkImageView[]? layers)
    {
        if (view.IsNotNull) InvalidateObject(view.Handle);
        if (mips != null) foreach (VkImageView v in mips) if (v.IsNotNull) InvalidateObject(v.Handle);
        if (layers != null) foreach (VkImageView v in layers) if (v.IsNotNull) InvalidateObject(v.Handle);
    }

    private VkResult MakeSetPool(out VkDescriptorPool pool)
    {
        VkDescriptorPoolSize* sizes = stackalloc VkDescriptorPoolSize[5]
        {
            new() { type = VkDescriptorType.CombinedImageSampler, descriptorCount = SetsPerPool * SampledSlots },
            new() { type = VkDescriptorType.UniformBuffer, descriptorCount = SetsPerPool * Math.Max(UniformSlots - _dynUbos, 1) },
            new() { type = VkDescriptorType.UniformBufferDynamic, descriptorCount = SetsPerPool * Math.Max(_dynUbos, 1) },
            new() { type = VkDescriptorType.StorageBuffer, descriptorCount = SetsPerPool * StorageSlots },
            new() { type = VkDescriptorType.StorageImage, descriptorCount = SetsPerPool * ImageSlots },
        };
        var ci = new VkDescriptorPoolCreateInfo { maxSets = SetsPerPool, poolSizeCount = 5, pPoolSizes = sizes };
        VkDescriptorPool p;
        VkResult r = _vkd.vkCreateDescriptorPool(&ci, &p);
        pool = p;
        return r;
    }

    /// <summary>An empty pool -- a spare past every submit in flight, reset, or a new one -- and an empty cache.</summary>
    private bool RetireSets()
    {
        ulong spareRaw;
        VkDescriptorPool fresh;
        if (cxrs_vk_set_pool_take_spare(_setsPool, cxrs_vk_timeline_completed(_tl), &spareRaw) != 0)
        {
            fresh = new VkDescriptorPool(spareRaw);
            _vkd.vkResetDescriptorPool(fresh, 0);
        }
        else if (MakeSetPool(out fresh) != VkResult.Success) return Fault("a new descriptor pool was refused");
        cxrs_vk_set_pool_install_fresh(_setsPool, fresh.Handle, Next);
        return true;
    }

    /// <summary>Standalone wrapper over the Verus-verified Rust <c>SetCache</c> (for off-device self-checks).</summary>
    private sealed class SetCache : IDisposable
    {
        private IntPtr _h = cxrs_vk_set_cache_new();

        public bool TryGet(ReadOnlySpan<BindingKey> key, out ulong set)
        {
            ulong s;
            byte ok;
            fixed (BindingKey* p = key) ok = cxrs_vk_set_cache_try_get(_h, p, (nuint)key.Length, &s);
            set = s;
            return ok != 0;
        }

        public void Add(ReadOnlySpan<BindingKey> key, ulong set)
        {
            fixed (BindingKey* p = key) cxrs_vk_set_cache_add(_h, p, (nuint)key.Length, set);
        }

        public bool TryGetHashed(ReadOnlySpan<BindingKey> key, int hash, out ulong set)
        {
            ulong s;
            byte ok;
            fixed (BindingKey* p = key) ok = cxrs_vk_set_cache_try_get_hashed(_h, p, (nuint)key.Length, (uint)hash, &s);
            set = s;
            return ok != 0;
        }

        public void AddHashed(ReadOnlySpan<BindingKey> key, int hash, ulong set)
        {
            fixed (BindingKey* p = key) cxrs_vk_set_cache_add_hashed(_h, p, (nuint)key.Length, (uint)hash, set);
        }

        public void Clear() => cxrs_vk_set_cache_clear(_h);

        public void InvalidateObject(ulong handle)
        {
            if (handle != 0) cxrs_vk_set_cache_invalidate_object(_h, handle);
        }

        public void InvalidateSampler(ulong handle)
        {
            if (handle != 0) cxrs_vk_set_cache_invalidate_sampler(_h, handle);
        }

        public void Dispose()
        {
            if (_h == IntPtr.Zero) return;
            cxrs_vk_set_cache_free(_h);
            _h = IntPtr.Zero;
        }
    }
}
