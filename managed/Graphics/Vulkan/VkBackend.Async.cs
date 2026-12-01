using System;
using System.Collections.Generic;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>
/// The async compute queue: a second queue on a compute-only family with its own slots and timeline, on plumbing the
/// transfer queue shares. Join and beside tracking live in the verified Rust timeline state (<c>cxrs</c>).
/// </summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>A second queue's recording resources and timeline: the async queue's, or the transfer queue's.</summary>
    private sealed class QueueLane(VkQueue queue, uint family, VkCommandPool pool, VkSemaphore timeline, IntPtr slotLane)
    {
        public readonly VkQueue Queue = queue;
        public readonly uint Family = family;
        public readonly VkCommandPool Pool = pool;
        public readonly VkSemaphore Timeline = timeline;
        public readonly IntPtr SlotLane = slotLane;
        public readonly List<Slot> Slots = new();
    }

    /// <summary>Null on a device with no compute-only family: an async list then runs on the graphics queue.</summary>
    private readonly QueueLane? _async;
    private bool _onAsync => cxrs_vk_timeline_on_async(_tl) != 0;
    private bool _besideNow => cxrs_vk_timeline_beside_now(_tl) != 0;
    private long _asyncRec = -1;
    /// <summary>An image the async recording reached that was not <see cref="ImageUse.Async"/>, or crossed with beside.</summary>
    private string? _crossed;
    /// <summary>A refused async recording's barriers never ran: the lane's next recording opens with a full barrier.</summary>
    private bool _resyncAsync;
    /// <summary>A list with no commands, so uploads waiting for a graphics submit's head get one ahead of an async submit.</summary>
    private CommandList? _uploadList;

    /// <summary>The first family of <paramref name="families"/> with queues that computes and does not draw, or -1.</summary>
    private static int AsyncFamily(ReadOnlySpan<VkQueueFamilyProperties> families)
    {
        int n = families.Length;
        if (n == 0) return -1;
        uint* flags = stackalloc uint[n];
        uint* counts = stackalloc uint[n];
        for (int k = 0; k < n; k++)
        {
            flags[k] = (uint)families[k].queueFlags;
            counts[k] = families[k].queueCount;
        }
        return cxrs_vk_pick_async_family(flags, counts, (nuint)n);
    }

    /// <summary><paramref name="phys"/>'s queue families, read off the device.</summary>
    private static VkQueueFamilyProperties[] Families(VkInstanceApi vki, VkPhysicalDevice phys)
    {
        uint n = 0;
        vki.vkGetPhysicalDeviceQueueFamilyProperties(phys, &n, null);
        var f = new VkQueueFamilyProperties[n];
        fixed (VkQueueFamilyProperties* p = f) vki.vkGetPhysicalDeviceQueueFamilyProperties(phys, &n, p);
        return f;
    }

    private QueueLane OpenLane(uint family, string name)
    {
        _vkd.vkGetDeviceQueue(family, 0, out VkQueue q);
        var pci = new VkCommandPoolCreateInfo { flags = VkCommandPoolCreateFlags.ResetCommandBuffer, queueFamilyIndex = family };
        VkCommandPool pool;
        Check(_vkd.vkCreateCommandPool(&pci, &pool), $"vkCreateCommandPool ({name})");
        return new QueueLane(q, family, pool, MakeTimeline(), cxrs_vk_slot_lane_new());
    }

    /// <summary><see cref="Submit(CommandList)"/> for a graphics list that runs beside the async submit made before it.</summary>
    internal bool SubmitAlongside(CommandList list) => Submit(list, -1, beside: true);

    /// <summary>The graphics family and the async one, and with <paramref name="transfer"/> the transfer one.</summary>
    private void Share(ref VkSharingMode mode, ref uint count, ref uint* families, uint* fams, bool transfer)
    {
        uint n = 0;
        fams[n++] = _family;
        if (_async != null) fams[n++] = _async.Family;
        if (transfer && _transfer != null) fams[n++] = _transfer.Family;
        if (n == 1) return;
        mode = VkSharingMode.Concurrent;
        count = n;
        families = fams;
    }

    /// <summary>Uploads still waiting for a graphics submit's head get one of their own ahead of an async submit.</summary>
    private bool UploadsAhead()
    {
        UploadState u = _upload;
        if (!u.Pending && u.Acquire.Count == 0 && cxrs_vk_timeline_shipped_join(_tl) == 0) return true;
        _uploadList ??= new CommandList("vulkan uploads");
        _uploadList.Reset();
        return Submit(_uploadList, -1);
    }

    /// <summary>A second queue's objects, after the device is idle.</summary>
    private void DisposeLane(QueueLane? lane)
    {
        if (lane == null) return;
        foreach (Slot s in lane.Slots)
            if (s.Stage.IsNotNull) Vma.vmaDestroyBuffer(_vma, s.Stage, s.StageAlloc);
        cxrs_vk_slot_lane_free(lane.SlotLane);
        _vkd.vkDestroySemaphore(lane.Timeline);
        _vkd.vkDestroyCommandPool(lane.Pool);
    }
}
