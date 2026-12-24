using System;
using System.Collections.Generic;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy.Db;

/// <summary>What the registry asks of the device, in one place, so that a self-check can answer instead.</summary>
internal static unsafe partial class TexRegistry
{
    /// <summary>The device as the registry sees it: names, uploads at once, and the transfer lane that finishes later.
    /// Asked at the frame's own point, under no lock of the registry's.</summary>
    private abstract class TexDevice
    {
        public abstract uint NewName();
        /// <summary>The handle records hold for <paramref name="name"/>, 0 when the device made none.</summary>
        public abstract ulong HandleOf(uint name);
        public abstract bool Has(uint name);
        /// <summary><paramref name="from"/>'s texels under <paramref name="to"/> with another sampler.</summary>
        public abstract bool Clone(uint from, uint to, bool clamp, bool nearest, bool mip);
        public abstract void Forget(uint name);
        /// <summary>The job's texels under a new name, or 0 and why not.</summary>
        public abstract uint Upload(Job j, out string? why);

        /// <summary>Is there a transfer lane?</summary>
        public abstract bool HasTransfer { get; }
        /// <summary>Has the device been replaced since the last ask? What it was transferring went with it.</summary>
        public abstract bool Renewed();
        public abstract bool HasRoom(long bytes);
        /// <summary>Stage the job for <paramref name="tag"/>: a reason when it is refused, <paramref name="parked"/> when
        /// it waits in memory for room and can be drawn as it is, <paramref name="noStaging"/> when the lane is full now.</summary>
        public abstract string? Begin(Job j, uint name, uint tag, out bool parked, out bool noStaging);
        /// <summary>The transfers that finished, into <paramref name="tags"/>.</summary>
        public abstract int Poll(List<uint> tags);
        /// <summary>Send what was staged; <paramref name="refused"/> gets the tags the queue would not take.</summary>
        public abstract void Submit(List<uint> refused);
        /// <summary>Seat <paramref name="tag"/>'s image under its name; false when the device changed meanwhile.</summary>
        public abstract bool Complete(uint tag);
        /// <summary>Destroy <paramref name="tag"/>'s image: nobody wants it any more.</summary>
        public abstract void Abandon(uint tag);
        /// <summary>Forget every image in transfer, without destroying: the device they were on is gone.</summary>
        public abstract void DropTransfers();
    }

    /// <summary>The session's: <see cref="VkTextures"/> and the backend behind it.</summary>
    private sealed class VkTexDevice : TexDevice
    {
        private readonly record struct Moving(uint Name, ImageId Image, SamplerId SamplerId, Format Fmt, int W, int H, int Mips,
                                              bool Grey, SamplerDesc Sampler, string Label, long Bytes);

        private readonly Dictionary<uint, Moving> _moving = new();
        private VkBackend? _on;
        /// <summary>The backend this frame; read once by <see cref="Renewed"/>, which the drain asks first.</summary>
        private VkBackend? _vk;

        public override uint NewName() => VkTextures.NewName();
        public override ulong HandleOf(uint name) => VkTextures.HandleOf(name);
        public override bool Has(uint name) => VkTextures.Has(name);
        public override bool Clone(uint from, uint to, bool clamp, bool nearest, bool mip) => VkTextures.Clone(from, to, VkSampler(clamp, nearest, mip));
        public override void Forget(uint name) => VkTextures.Forget(name);

        /// <summary>One image for the whole chain, then one level at a time. Never respecify: a mip read after
        /// respecification returned undefined pixels on Mesa/radeonsi, which is the bug behind every-mip-but-the-base-wrong.</summary>
        public override uint Upload(Job j, out string? why)
        {
            uint n = VkTextures.NewName();
            why = MirrorJob(n, j);
            if (why == null && VkTextures.Has(n)) return n;
            why ??= "the image was made and then gone";
            return 0;
        }

        public override bool HasTransfer => _vk is { HasTransfer: true };

        public override bool Renewed()
        {
            _vk = VkTextures.Device(_log);
            if (_on == _vk) return false;
            _on = _vk;
            _moving.Clear();
            return true;
        }

        public override bool HasRoom(long bytes) => _vk!.HasAsyncStagingRoom(bytes);

        public override string? Begin(Job j, uint name, uint tag, out bool parked, out bool noStaging)
        {
            VkBackend vk = _vk!;
            string? why = MirrorJobAsync(vk, name, j, out ImageId img, out SamplerId sid, out Format fmt, out int levels, out bool grey,
                                         out SamplerDesc sampler, out string label, out long bytes, out parked, out noStaging);
            if (noStaging || why != null || parked) return why;
            _moving[tag] = new Moving(name, img, sid, fmt, j.W, j.H, levels, grey, sampler, label, bytes);
            vk.TagAsyncUpload(tag);
            return null;
        }

        public override int Poll(List<uint> tags) => _vk!.PollAsyncTransfers(tags);
        public override void Submit(List<uint> refused) => _vk!.SubmitAsyncTransfers(refused);

        public override bool Complete(uint tag)
        {
            if (!_moving.Remove(tag, out Moving m)) return false;
            SamplerDesc sampler = m.Sampler;
            if (VkTextures.CompleteAsync(_vk!, m.Name, m.Image, m.SamplerId, m.Fmt, m.W, m.H, m.Mips, m.Grey, in sampler, m.Label, m.Bytes)) return true;
            _vk!.Destroy(m.Image);
            return false;
        }

        public override void Abandon(uint tag)
        {
            if (_moving.Remove(tag, out Moving m)) _vk!.Destroy(m.Image);
        }

        public override void DropTransfers() { _moving.Clear(); _on = null; }
    }

    /// <summary>What stands in for the world outside the registry while a self-check plays a script through it. Every
    /// field is null, and nothing here is asked, in a session.</summary>
    private sealed class TexStandIn
    {
        /// <summary>Answers for the device.</summary>
        public TexDevice? Device;
        /// <summary>Where a resource is: its location, what it is, or why it is not there. Asked for the texture's
        /// <c>.txi</c> too, which answers false when there is none.</summary>
        public LocateStandIn? Locate;
        /// <summary>Reads and decodes a job, and answers its <c>.txi</c>, null when it has none.</summary>
        public Func<Job, string?>? Decode;
        /// <summary>The time the drain's budget is measured on, in <see cref="System.Diagnostics.Stopwatch"/> ticks.</summary>
        public Func<long>? Ticks;
        /// <summary>Lets the least recently used model go; false when none is idle.</summary>
        public Func<bool>? EvictModel;
        /// <summary>No worker thread starts or takes a job: the script does. Set under <see cref="_gate"/>.</summary>
        public bool ByHand;
    }

    private delegate bool LocateStandIn(string resref, ushort? resType, bool raw, out TexLoadRead.TexLocation loc, out TexKind found, out string? why);

    private static readonly TexStandIn _stand = new();
    private static readonly VkTexDevice _vkDevice = new();
    private static TexDevice Device => _stand.Device ?? _vkDevice;

    private static long Ticks() => _stand.Ticks?.Invoke() ?? System.Diagnostics.Stopwatch.GetTimestamp();

    /// <summary>Can a resource be looked up? Attaches to the engine's manager the first time.</summary>
    private static bool ResourcesReady(out string? why)
    {
        why = null;
        return _stand.Locate != null || ResLocate.Ready || ResLocate.Attach(out why);
    }
}
