using System;
using System.IO;
using System.Threading;
using CX.Framework;
using Vortice.Vulkan;

namespace CX.Graphics.Rhi;

internal sealed unsafe partial class VkBackend
{
    /// <summary>The device's pipeline cache, every pipeline made through it, seeded from the file a past session saved
    /// for this driver; and whether a pipeline has been made since the last save.</summary>
    private VkPipelineCache _pipeCache;
    private volatile bool _pipeCacheDirty;
    private bool _pipeCacheSeeded;
    private string _pipeCachePath = "";

    internal bool PipelineCacheSeeded => _pipeCacheSeeded;

    /// <summary>Open the pipeline cache from CX's shader cache folder, under a name carrying the driver's own cache identity
    /// so another GPU or driver never hands this one its data. An unreadable or refused file starts it empty.</summary>
    private void OpenPipelineCache(in VkPhysicalDeviceProperties props)
    {
        fixed (byte* u = props.pipelineCacheUUID)
            _pipeCachePath = Path.Combine(ShaderCache.Dir,
                $"vk-pipelines-{props.vendorID:x}-{props.deviceID:x}-{Convert.ToHexString(new ReadOnlySpan<byte>(u, 16))}.bin");
        byte[] seed = PipelineSeed(_pipeCachePath);
        // after the read, never before it: the file this driver answers for outlives any sweep
        ShaderCache.Retire(ShaderCache.Dir, Path.GetFileName(_pipeCachePath), _log);
        VkPipelineCache cache;
        fixed (byte* p = seed)
        {
            var ci = new VkPipelineCacheCreateInfo { initialDataSize = (nuint)seed.Length, pInitialData = p };
            if (_vkd.vkCreatePipelineCache(&ci, null, &cache) == VkResult.Success)
            {
                _pipeCache = cache;
                _pipeCacheSeeded = seed.Length > 0;
                _log.Info($"VkBackend: pipeline cache {(seed.Length > 0 ? $"seeded with {seed.Length} bytes from" : "empty, saved to")} {_pipeCachePath}");
                return;
            }
        }
        var empty = new VkPipelineCacheCreateInfo();
        if (_vkd.vkCreatePipelineCache(&empty, null, &cache) == VkResult.Success) _pipeCache = cache;
        _log.Info($"VkBackend: the driver refused the saved pipeline cache -- starting empty");
    }

    /// <summary>The bytes a saved pipeline cache at <paramref name="path"/> seeds the driver with; empty when there are none.</summary>
    internal static byte[] PipelineSeed(string path) => CacheFile.Read(path) ?? [];

    /// <summary>The worker holding the last blob handed off, while it holds it: the blob is a hundred megabytes and the
    /// file write is not the frame's work. One write is in flight at a time; a save that finds it busy leaves the dirty
    /// flag standing and the next cadence hands off instead.</summary>
    private Thread? _pipeCacheWriter;

    /// <summary>Write the pipeline cache back when a pipeline was made since the last write; cheap otherwise. Called on
    /// a cadence by the frame and at teardown. <paramref name="wait"/> writes on the calling thread -- teardown, where
    /// no later cadence comes. On the periodic path, both <c>vkGetPipelineCacheData</c> (which serializes a 100-300 MiB
    /// driver cache) and the disk write run on <c>cx-pipecache</c> so the frame thread never stalls; <c>vkMergePipelineCaches</c>
    /// and <c>vkDestroyPipelineCache</c> synchronize against <see cref="_pipeCacheWriter"/>.</summary>
    internal void SavePipelineCache(bool wait = false)
    {
        if (wait && _pipeCacheWriter is { IsAlive: true } busy) busy.Join();
        if (!RustHost.P16VkPipelineCacheCanStartSave(_pipeCacheDirty, _pipeCache.IsNotNull, wait, _pipeCacheWriter is { IsAlive: true })) return;
        _pipeCacheDirty = false;
        VkPipelineCache cache = _pipeCache;
        string path = _pipeCachePath;
        ExtenderLog log = _log;
        if (wait)
        {
            if (!DumpPipelineCache(cache, path, log)) _pipeCacheDirty = true;
            return;
        }
        var t = new Thread(() =>
        {
            // the worker inherits the frame thread's affinity, which may be pinned: cleared HERE, on the worker,
            // so the wait: true path cannot unpin the caller for the rest of the session
            Affinity.ClearThis();
            if (!DumpPipelineCache(cache, path, log)) _pipeCacheDirty = true;
        })
        { IsBackground = true, Name = "cx-pipecache", Priority = ThreadPriority.BelowNormal };
        _pipeCacheWriter = t;
        try { t.Start(); }
        catch { _pipeCacheDirty = true; throw; }
    }

    /// <summary>True while <c>cx-pipecache</c> is reading <see cref="_pipeCache"/> via <c>vkGetPipelineCacheData</c>,
    /// during which Vulkan 1.3 forbids concurrent <c>vkMergePipelineCaches</c> writes to <see cref="_pipeCache"/>.</summary>
    private bool PipeCacheSaveInFlight => _pipeCacheWriter is { IsAlive: true };

    /// <summary>Serialize <paramref name="cache"/> into native memory (avoiding a 100+ MiB managed LOH allocation)
    /// and persist it atomically to <paramref name="path"/>. Safe off the frame thread while no merge or destroy targets
    /// <paramref name="cache"/>.</summary>
    private bool DumpPipelineCache(VkPipelineCache cache, string path, ExtenderLog log)
    {
        nuint n = 0;
        if (_vkd.vkGetPipelineCacheData(cache, &n, null) != VkResult.Success || !RustHost.P16VkPipelineCacheSizeValid(n))
            return true;   // empty or invalid size -- nothing to retry until another pipeline lands
        var buf = new NativeBuffer<byte>();
        if (!buf.Take((int)n)) return false;
        try
        {
            if (_vkd.vkGetPipelineCacheData(cache, &n, buf.Pointer) != VkResult.Success) return false;
            int len = (int)Math.Min(n, (nuint)buf.Length);
            return WriteCacheFile(buf.Span[..len], path, log);
        }
        finally { buf.Free(); }
    }

    /// <summary>Put <paramref name="blob"/> at <paramref name="path"/> through a temporary beside it, so a half-written
    /// file is never the one a later session seeds the driver from. False, loudly, when it did not land.</summary>
    internal static bool WriteCacheFile(ReadOnlySpan<byte> blob, string path, ExtenderLog log)
    {
        if (CacheFile.Write(path, blob)) return true;
        log.Always($"VkBackend: the pipeline cache was NOT saved to {path}; the next session rebuilds its pipelines");
        return false;
    }
}
