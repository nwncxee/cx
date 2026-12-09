using System;
using System.Collections.Generic;
using CX.Framework;
using System.Runtime.InteropServices;
using CX.Rhi;
using CX.Services.Plugins.Host;
using Vortice.Vulkan;
using static Vortice.Vulkan.Vulkan;

namespace CX.Graphics.Rhi;

/// <summary>The device as plugins meet it: the extensions and features <see cref="VulkanHost"/>'s requests add to the
/// instance and the device, the handles it hands out while the device lives, and a plugin upscaler
/// (<see cref="UpscaleHost"/>) standing in for FSR on the <see cref="UpscaleCmd"/> FSR takes.</summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>Plugins asked for <c>bufferDeviceAddress</c> and the device was opened with it.</summary>
    private bool _plugAddresses;

    /// <summary><paramref name="names"/> as NUL-terminated bytes, kept only where <paramref name="has"/> offers one and none of
    /// <paramref name="taken"/> (the list's own, NUL-terminated) already names it.</summary>
    private static byte[][] Offered(string[] names, Func<byte[], bool> has, params byte[][] taken)
    {
        var keep = new List<byte[]>();
        foreach (string s in names)
        {
            byte[] b = System.Text.Encoding.ASCII.GetBytes(s + "\0");
            bool dup = false;
            foreach (byte[] t in taken) dup |= t.AsSpan().SequenceEqual(b);
            foreach (byte[] k in keep) dup |= k.AsSpan().SequenceEqual(b);
            if (!dup && has(b)) keep.Add(b);
        }
        return keep.ToArray();
    }

    /// <summary>Does the device carry <c>bufferDeviceAddress</c>?</summary>
    private bool BufferDeviceAddress(VkPhysicalDevice d)
    {
        var f12 = new VkPhysicalDeviceVulkan12Features();
        var f2 = new VkPhysicalDeviceFeatures2 { pNext = &f12 };
        _vki.vkGetPhysicalDeviceFeatures2(d, &f2);
        return f12.bufferDeviceAddress;
    }

    /// <summary>The instance extensions plugins asked for, appended to <paramref name="ci"/>'s list where the loader offers
    /// them and the list does not already hold them; each request is answered. The returned list must outlive
    /// <c>vkCreateInstance</c>.</summary>
    private static PlugExtList PlugWidenInstance(ref VkInstanceCreateInfo ci)
    {
        byte[][] taken = Names(ci.ppEnabledExtensionNames, ci.enabledExtensionCount);
        var extra = new List<byte[]>();
        IReadOnlyList<VulkanHost.Request> reqs = VulkanHost.Requests;
        for (int id = 0; id < reqs.Count; id++)
        {
            VulkanHost.Request r = reqs[id];
            if (r.Device) continue;
            byte[][] ok = Offered(r.Names, n => InstanceHas(n), [.. taken, .. extra]);
            extra.AddRange(ok);
            VulkanHost.Grant(id, ok.Length, Missing(r.Names, n => InstanceHas(n), "the Vulkan loader"));
        }
        return PlugWiden(ref ci.ppEnabledExtensionNames, ref ci.enabledExtensionCount, [.. extra]);
    }

    /// <summary>The names of <paramref name="names"/> <paramref name="has"/> lacks, as a reason, or "" when none.</summary>
    private static string Missing(string[] names, Func<byte[], bool> has, string who)
    {
        var missing = new List<string>();
        foreach (string w in names) if (!has(System.Text.Encoding.ASCII.GetBytes(w + "\0"))) missing.Add(w);
        return missing.Count == 0 ? "" : $"{who} does not offer {string.Join(", ", missing)}";
    }

    /// <summary>The device extensions plugins asked for and this GPU takes, each request answered and said on cx.log: one
    /// for another vendor, or whose features or every name the device lacks, is dropped whole. Sets
    /// <see cref="_plugAddresses"/>. <paramref name="taken"/> is the device list CX builds itself.</summary>
    private byte[][] PlugPlanDevice(VkPhysicalDevice phys, byte[][] taken, ExtenderLog log)
    {
        VkPhysicalDeviceProperties props;
        _vki.vkGetPhysicalDeviceProperties(phys, &props);
        bool bda = BufferDeviceAddress(phys);
        var extra = new List<byte[]>();
        IReadOnlyList<VulkanHost.Request> reqs = VulkanHost.Requests;
        for (int id = 0; id < reqs.Count; id++)
        {
            VulkanHost.Request r = reqs[id];
            if (!r.Device) continue;
            string why;
            int granted = 0;
            if (r.Vendor != 0 && props.vendorID != r.Vendor) why = $"this GPU's vendor is 0x{props.vendorID:x4}, the request is for 0x{r.Vendor:x4}";
            else if ((r.Features & VulkanHost.FeatureBufferDeviceAddress) != 0 && !bda) why = "the driver lacks bufferDeviceAddress -- update it";
            else
            {
                byte[][] had = [.. taken, .. extra];
                byte[][] ok = Offered(r.Names, n => HasExt(_vki, phys, n), had);
                granted = ok.Length + Held(r.Names, had);
                if (granted == 0) why = "the driver offers none of them -- update it";
                else
                {
                    why = Missing(r.Names, n => HasExt(_vki, phys, n), "the driver");
                    extra.AddRange(ok);
                    _plugAddresses |= (r.Features & VulkanHost.FeatureBufferDeviceAddress) != 0;
                }
            }
            VulkanHost.Grant(id, granted, why);
            log.Always(granted > 0 ? $"VkBackend: plugin {r.Plugin}'s {granted} device extension(s) on{(why.Length > 0 ? $" ({why})" : "")}"
                                   : $"VkBackend: plugin {r.Plugin}'s device extensions are off: {why}");
        }
        return [.. extra];
    }

    /// <summary>How many of <paramref name="names"/> <paramref name="list"/> already holds.</summary>
    private static int Held(string[] names, byte[][] list)
    {
        int n = 0;
        foreach (string s in names)
        {
            byte[] b = System.Text.Encoding.ASCII.GetBytes(s + "\0");
            foreach (byte[] t in list) if (t.AsSpan().SequenceEqual(b)) { n++; break; }
        }
        return n;
    }

    /// <summary>The NUL-terminated names of a create-info's extension list.</summary>
    private static byte[][] Names(byte** list, uint n)
    {
        var names = new byte[n][];
        for (uint k = 0; k < n; k++)
        {
            ReadOnlySpan<byte> name = MemoryMarshal.CreateReadOnlySpanFromNullTerminated(list[k]);
            names[k] = new byte[name.Length + 1];
            name.CopyTo(names[k]);
        }
        return names;
    }

    /// <summary>Points <paramref name="list"/> at a native copy of itself with <paramref name="extra"/> appended; the copy
    /// lives until the returned owner is disposed. No change when there is nothing to add.</summary>
    private static PlugExtList PlugWiden(ref byte** list, ref uint n, byte[][] extra)
    {
        var owner = new PlugExtList();
        if (extra.Length == 0) return owner;
        byte** wide = (byte**)owner.Alloc((nuint)((n + (uint)extra.Length) * (uint)sizeof(byte*)));
        for (uint k = 0; k < n; k++) wide[k] = list[k];
        uint had = n;
        foreach (byte[] e in extra)
        {
            bool dup = false;
            for (uint k = 0; k < had && !dup; k++) dup = MemoryMarshal.CreateReadOnlySpanFromNullTerminated(list[k]).SequenceEqual(e.AsSpan(0, e.Length - 1));
            if (dup) continue;   // CX's own list already holds it
            byte* b = (byte*)owner.Alloc((nuint)e.Length);
            Marshal.Copy(e, 0, (IntPtr)b, e.Length);
            wide[n++] = b;
        }
        list = wide;
        return owner;
    }

    /// <summary>The native blocks a widened extension list holds, freed together. Device creation only: cold.</summary>
    private sealed class PlugExtList : IDisposable
    {
        private readonly List<IntPtr> _blocks = new();
        public void* Alloc(nuint bytes) { void* p = NativeMemory.Alloc(bytes); _blocks.Add((IntPtr)p); return p; }
        public void Dispose() { foreach (IntPtr p in _blocks) NativeMemory.Free((void*)p); _blocks.Clear(); }
    }

    /// <summary>The device is whole: its handles go to plugins and <c>vulkan.ready</c> fires.</summary>
    private void PlugUp()
    {
        FsrDevice d = FfxDevice();
        VkPhysicalDeviceProperties props;
        _vki.vkGetPhysicalDeviceProperties(_phys, &props);
        VulkanHost.Up(this, new CxVulkanDeviceInfo
        {
            Instance = (void*)_inst.Handle, PhysicalDevice = (void*)_phys.Handle, Device = (void*)_device.Handle,
            Queue = (void*)_queue.Handle, QueueFamily = _family, VendorId = props.vendorID, ApiVersion = ApiFloor.Value,
            Features = _plugAddresses ? VulkanHost.FeatureBufferDeviceAddress : 0u,
            GetInstanceProcAddr = d.Gipa, GetDeviceProcAddr = d.Gdpa,
        });
    }

    /// <summary>The device's plugin upscaler: the one <see cref="PluginUpscaleReady"/> last asked for (-1 when FSR was),
    /// the sizes it was readied for, and its refusal, which holds for the device's life.</summary>
    private sealed class PlugUpscaleState
    {
        public int Active = -1, Readied = -1;
        public readonly SizeSettle Settle = new();
        public (int, int, int, int) Sizes;
        public string? Refused;
    }

    private readonly PlugUpscaleState _plugUp = new();

    /// <summary>Is plugin upscaler <paramref name="up"/> ready for frames up to <paramref name="maxW"/> x <paramref name="maxH"/>
    /// upscaled to <paramref name="displayW"/> x <paramref name="displayH"/>? Null when it is; otherwise why not. The
    /// plugin hears a new size once it has held, as FSR's context is replaced.</summary>
    internal string? PluginUpscaleReady(int up, int maxW, int maxH, int displayW, int displayH)
    {
        PlugUpscaleState s = _plugUp;
        if (s.Refused != null) return s.Refused;
        s.Active = up;
        var size = (maxW, maxH, displayW, displayH);
        if (s.Readied == up && s.Sizes == size) { s.Settle.Clear(); return null; }
        if (s.Readied == up && !s.Settle.Held(size)) return Settling;
        if (UpscaleHost.Ready(up, maxW, maxH, displayW, displayH, out string why) != 0)
        {
            s.Refused = why;
            _log.Always($"VkBackend: {UpscaleHost.Label(up)} refused: {why}");
            return why;
        }
        s.Readied = up;
        s.Sizes = size;
        return null;
    }

    /// <summary>The plugin upscaler refused at a record, for the post stack to stand it down and say why.</summary>
    internal string? PluginUpscaleRefusal => _plugUp.Refused;

    /// <summary>cx.upscale's retire: <paramref name="fn"/>(<paramref name="user"/>) once no submit recorded so far can reach
    /// what it frees. False off the device's thread.</summary>
    internal bool RetireForPlugin(delegate* unmanaged[Cdecl]<void*, void> fn, void* user)
    {
        if (Environment.CurrentManagedThreadId != _thread) return false;
        nint f = (nint)fn, u = (nint)user;
        Later(() => ((delegate* unmanaged[Cdecl]<void*, void>)f)((void*)u));
        return true;
    }

    /// <summary>One plugin upscale recorded into the frame's command buffer: the inputs in SHADER_READ_ONLY and the output in
    /// GENERAL, as FSR takes them. Per frame: nothing allocates unless the plugin refuses.</summary>
    private bool UpscalePlugin(UpscaleCmd c)
    {
        PlugUpscaleState s = _plugUp;
        if (!_images.TryGet(c.Color.Value, out VkImg color) || !_images.TryGet(c.Depth.Value, out VkImg depth)
            || !_images.TryGet(c.Motion.Value, out VkImg motion) || !_images.TryGet(c.Output.Value, out VkImg output))
            return Fault("Upscale: a stale image");
        if ((output.Desc.Use & ImageUse.Storage) == 0) return Fault($"Upscale into {output.Desc.Label}, which is not a storage image");
        Transition(color, VkImageLayout.ShaderReadOnlyOptimal, false);
        Transition(depth, VkImageLayout.ShaderReadOnlyOptimal, false);
        Transition(motion, VkImageLayout.ShaderReadOnlyOptimal, false);
        Transition(output, VkImageLayout.General);
        Flush();
        var r = new CxUpscaleRecordData
        {
            Cmd = (void*)_cmd.Handle, Color = Plug(color), Depth = Plug(depth), Motion = Plug(motion), Output = Plug(output),
            JitterX = c.JitterX, JitterY = c.JitterY, MvScaleX = c.MvScaleX, MvScaleY = c.MvScaleY,
            RenderW = (uint)c.RenderW, RenderH = (uint)c.RenderH, OutputW = (uint)output.Desc.W, OutputH = (uint)output.Desc.H,
            FrameMs = c.FrameMs, NearZ = c.Near, FarZ = c.Far, FovY = c.FovY, Reset = c.Reset ? 1u : 0u,
        };
        byte* why = stackalloc byte[UpscaleHost.WhyBytes];
        int e = UpscaleHost.Record(s.Active, &r, why);
        output.Written = true;
        // the plugin may have bound its own pipelines and sets on the compute point, which disturbs the bindless set there
        BindBindless();
        if (e == UpscaleHost.Refuse)
        {
            s.Refused = UpscaleHost.Why(why, e);
            _log.Always($"VkBackend: {UpscaleHost.Label(s.Active)} refused: {s.Refused}");
            return true;   // the frame keeps its un-upscaled colour this once; the next asks FSR
        }
        return e == 0 || Fault($"Upscale: {UpscaleHost.Label(s.Active)}'s record returned {e}: {UpscaleHost.Why(why, e)}");
    }

    private static CxUpscaleImageData Plug(VkImg i)
        => new() { Image = i.Image.Handle, View = i.View.Handle, Format = (int)Of(i.Desc.Fmt), Width = (uint)i.Desc.W, Height = (uint)i.Desc.H };
}
