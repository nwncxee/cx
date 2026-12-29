using System;
using System.Threading;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy.Db;

public static unsafe partial class MeshArena
{
    /// <summary>All the arena asks of the device its buffers live on. A self-check puts its own in with
    /// <see cref="DeviceForCheck"/>, with a clock it moves by hand.</summary>
    internal abstract class Device
    {
        /// <summary>What the arena tells one device from another by.</summary>
        internal readonly uint Key = Interlocked.Increment(ref _device.Made);
        internal abstract BufferId Create(long bytes, BufferUse use, string label);
        /// <summary>A buffer that may grow to <paramref name="bytes"/>, with no memory yet; null where there are none, and
        /// the arena then makes a longer one with <see cref="Create"/> each time.</summary>
        internal virtual BufferId Reserve(long bytes, BufferUse use, string label) => default;
        /// <summary>Memory for the first <paramref name="bytes"/> of a reserved buffer; the bytes it has it for now.</summary>
        internal virtual long Back(BufferId b, long bytes) => 0;
        internal abstract void Destroy(BufferId b);
        /// <summary>A copy into staging memory. Under the arena's lock: it calls nothing of the arena's.</summary>
        internal abstract bool Upload(BufferId b, long offset, ReadOnlySpan<byte> bytes);
        /// <summary>Frames so far: what a refused grow waits by.</summary>
        internal abstract long Frame { get; }
        /// <summary>The submit something freed now must outlive.</summary>
        internal abstract long FreeStamp { get; }
        /// <summary>Calls <paramref name="fn"/>(<paramref name="arg"/>, ran) once <paramref name="stamp"/> has passed, at
        /// once with false when it cannot be asked.</summary>
        internal abstract void WhenPassed(long stamp, Action<int, bool> fn, int arg);
        /// <summary>Waits out the frames in flight.</summary>
        internal abstract bool FinishInFlight();
        /// <summary>After it: the last submit made, or <see cref="long.MaxValue"/> when no list is being recorded that
        /// could still draw what is let go.</summary>
        internal abstract long Finished { get; }
    }

    /// <summary>A session's device.</summary>
    private sealed class VkDevice(VkBackend vk) : Device
    {
        internal readonly VkBackend Vk = vk;
        internal override BufferId Create(long bytes, BufferUse use, string label)
            => Vk.CreateBuffer(new BufferDesc(bytes, use, MemoryKind.Device, label));
        internal override BufferId Reserve(long bytes, BufferUse use, string label)
            => _device.Whole ? default : Vk.Reserve(new BufferDesc(bytes, use, MemoryKind.Device, label));
        internal override long Back(BufferId b, long bytes) => Vk.Back(b, bytes);
        internal override void Destroy(BufferId b) => Vk.Destroy(b);
        internal override bool Upload(BufferId b, long offset, ReadOnlySpan<byte> bytes) => Vk.Upload(b, offset, bytes);
        internal override long Frame => Vk.Frame;
        internal override long FreeStamp => Vk.FreeStamp;
        internal override void WhenPassed(long stamp, Action<int, bool> fn, int arg) => Vk.WhenPassed(stamp, fn, arg);
        internal override bool FinishInFlight() => Vk.FinishInFlight();
        internal override long Finished => Vk.Recording ? Vk.Submits : long.MaxValue;
    }

    private sealed class DeviceState
    {
        /// <summary>Devices so far.</summary>
        internal uint Made;
        internal VkDevice? Session;
        internal Device? Check;
        /// <summary>The one a pump is sending to.</summary>
        internal Device? Pumped;
        /// <summary>A self-check plays a device without growing buffers.</summary>
        internal bool Whole;
    }

    private static readonly DeviceState _device = new();

    /// <summary>The device a frame draws on, null before there is one: a pump at boot runs before anything can name
    /// the GPU the device is picked by, and never makes it.</summary>
    private static Device? Drawing()
        => _device.Check ?? (Renderer.OnVulkan && AlloyDevice.VulkanMade is VkBackend vk ? DeviceOf(vk) : null);

    private static Device DeviceOf(VkBackend vk)
    {
        VkDevice? d = _device.Session;
        return d != null && d.Vk == vk ? d : _device.Session = new VkDevice(vk);
    }

    /// <summary>From here on the arena makes whole buffers, as on a device without growing ones.</summary>
    internal static void WholeBuffersForCheck(bool on) => _device.Whole = on;

    /// <summary>The device a self-check plays; null hands the arena back to the session's.</summary>
    internal static void DeviceForCheck(Device? d) => _device.Check = d;
}
