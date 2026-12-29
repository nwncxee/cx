using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Rhi;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

/// <summary>The self-checks' device: no GPU behind it, so nothing is made. Each create answers an id of its own and keeps the
/// name it was asked under, an upload succeeds and goes nowhere, and a call that reaches Rust finds a null device and is
/// refused. What a pass fills and binds can then be read where no driver is installed.</summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>What a <see cref="Headless"/> device hands out, null on a real one.</summary>
    internal sealed class HeadlessIds
    {
        private readonly List<string> _names = ["null"];

        /// <summary>The next id, under <paramref name="name"/>. No two kinds of object share one.</summary>
        public uint Make(string? name)
        {
            if (name is not { Length: > 0 }) name = "unnamed";
            string own = name;
            for (int k = 2; Numbered && _names.Contains(own); k++) own = $"{name} #{k}";
            _names.Add(own);
            return (uint)_names.Count - 1;
        }

        /// <summary>A name asked for again gets a number, so two objects made under one can be told apart.</summary>
        public bool Numbered;

        /// <summary>The name <paramref name="id"/> was made under.</summary>
        public string Name(uint id) => id < _names.Count ? _names[(int)id] : $"foreign {id}";

        /// <summary>The sky view's map, which is Rust's on a device; 0 before one is baked.</summary>
        public uint SkyMap;

        /// <summary>What a program that was built, and handed to the check instead of a device, declares.</summary>
        public Func<ProgGot, ProgView?>? Program;

        /// <summary>Handed each loose block a fill staged, with its members.</summary>
        public Action<LooseMember[], byte[]>? Filled;

        /// <summary>Handed the frame of each world pass in place of Rust, and answers whether it was recorded; with none Rust
        /// is asked, which refuses a device that is not there.</summary>
        public Func<RustAlloyWorldFrame, bool>? World;

        /// <summary>Handed what the caster cull is asked for in place of Rust, with the records it is given and which of them
        /// changed; answers whether it was done. With none, nothing is.</summary>
        public Func<RustAlloyGatherArgs, nint, int[], bool>? Gather;

        /// <summary>Handed each layered pass of the shadow bake in place of Rust, with its batches; answers whether it was recorded.</summary>
        public Func<RustAlloyCasterFrame, RustAlloyCasterBatch[], bool>? Casters;

        /// <summary>Whether a content pair's shadow twin is there: true, not at all, or null while it compiles.</summary>
        public Func<int, bool?>? Twin;

        /// <summary>Asked for the lightmap's own cubes when the bake queues them, behind the frame's other views.</summary>
        public Action? BakeCubes;

        /// <summary>How often the images of this device were moved.</summary>
        public int Moves;

        /// <summary>Memory that runs out and queues that refuse, for a check of who asks for what in which order; null on a
        /// device that makes everything.</summary>
        public Heap? Heap;

        /// <summary>The members of a block handed to Rust without some of them, by its handle there.</summary>
        public readonly Dictionary<ulong, LooseMember[]> Whole = [];
    }

    /// <summary>What a check answers in place of the device's memory and its transfer queue: each call one of the backend's.</summary>
    internal abstract class Heap
    {
        public long Frame;
        /// <summary>The last create was refused for want of room.</summary>
        public bool NoRoom;
        /// <summary>A readback takes its room from here too, as on a card with no memory of its own.</summary>
        public bool SharesHost;
        /// <summary>Bytes an eviction must free for the create just refused, as <c>cxrs_vk_res_evict_wanted</c> answers.</summary>
        public abstract long Wanted { get; }
        public abstract uint Create(in ImageDesc d, bool lastTry);
        public abstract uint Readback(long want, long least, out long bytes);
        public abstract bool Upload(uint image, int mip, ReadOnlySpan<byte> bytes);
        public abstract void GenerateMips(uint image);
        public abstract uint Bind(uint image, uint sampler);
        public abstract void Unbind(uint handle);
        public abstract void Destroy(uint image);
        public abstract void DestroyNow(uint image, uint handle);
        public abstract void Free(uint buffer);
        public abstract bool Submit(ReadOnlySpan<byte> list);
        public abstract bool Wait();
        public abstract bool Read(uint buffer, long offset, Span<byte> to);
        public abstract bool HasTransfer { get; }
        public abstract bool HasStaging(long bytes);
        public abstract bool Stage(uint image, int mip, ReadOnlySpan<byte> bytes);
        public abstract void Tag(uint tag);
        public abstract void Cancel(uint image);
        public abstract bool Send(List<uint>? refused);
        public abstract int Poll(List<uint> done);
    }

    /// <summary>Set on the self-checks' device alone.</summary>
    internal HeadlessIds? Fake { get; }

    /// <summary>A device for a check that reads what is filled and bound, with uniform offsets on
    /// <paramref name="uniformAlign"/> bytes and mesh shaders offered.</summary>
    internal static VkBackend Headless(ExtenderLog log, int uniformAlign) => new(log, uniformAlign);

    private VkBackend(ExtenderLog log, int uniformAlign)
    {
        _log = log;
        _thread = Environment.CurrentManagedThreadId;
        Caps = new DeviceCaps(16384, 2048, 8, 4, 48, 192, 32, 16, 1024, uniformAlign, 64, 16f, 8);
        _feat = new VkNative.DeviceFeaturesFfi { DepthClamp = 1, MeshShaders = 1 };
        Fake = new HeadlessIds();
        LentAt = GCHandle.ToIntPtr(GCHandle.Alloc(this, GCHandleType.Weak));
    }

    /// <summary>How Rust asks this device what it would ask a real one (<c>LentCalls</c> of <c>cxrs_tex_device_*</c>): the first
    /// argument of each is <see cref="LentAt"/>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct LentCalls
    {
        public delegate* unmanaged[Cdecl]<nint, long> Frame;
        public delegate* unmanaged[Cdecl]<nint, byte> SharesHost;
        public delegate* unmanaged[Cdecl]<nint, ImageDescFfi*, byte*, nuint, byte, byte*, uint> Image;
        public delegate* unmanaged[Cdecl]<nint, long> EvictWanted;
        public delegate* unmanaged[Cdecl]<nint, SamplerDescFfi*, uint> Sampler;
        public delegate* unmanaged[Cdecl]<nint, uint, int, byte*, nuint, byte> Upload;
        public delegate* unmanaged[Cdecl]<nint, uint, void> GenerateMips;
        public delegate* unmanaged[Cdecl]<nint, uint, uint, ulong> Bind;
        public delegate* unmanaged[Cdecl]<nint, ulong, void> Unbind;
        public delegate* unmanaged[Cdecl]<nint, uint, void> DropImage;
        public delegate* unmanaged[Cdecl]<nint, uint, ulong, void> DropNow;
        public delegate* unmanaged[Cdecl]<nint, long, long, long*, uint> Readback;
        public delegate* unmanaged[Cdecl]<nint, uint, void> DropBuffer;
        public delegate* unmanaged[Cdecl]<nint, byte*, nuint, byte> Submit;
        public delegate* unmanaged[Cdecl]<nint, byte> Wait;
        public delegate* unmanaged[Cdecl]<nint, uint, long, byte*, nuint, byte> Read;
        public delegate* unmanaged[Cdecl]<nint, long, byte> HasStaging;
        public delegate* unmanaged[Cdecl]<nint, uint, int, byte*, nuint, byte> Stage;
        public delegate* unmanaged[Cdecl]<nint, uint, void> Tag, Cancel;
        public delegate* unmanaged[Cdecl]<nint, uint*, nuint, nuint> Send, Poll;
    }

    /// <summary>The calls of a <see cref="Headless"/> device; null on a real one, which Rust asks itself.</summary>
    internal LentCalls* Lent => Fake == null ? null : _lent;
    /// <summary>This device's number for <see cref="Lent"/>.</summary>
    internal nint LentAt { get; }

    private static readonly LentCalls* _lent = MakeLent();

    private static LentCalls* MakeLent()
    {
        var l = (LentCalls*)NativeMemory.Alloc((nuint)sizeof(LentCalls));
        *l = new LentCalls
        {
            Frame = &LentFrame, SharesHost = &LentShares, Image = &LentImage, EvictWanted = &LentWanted, Sampler = &LentSampler,
            Upload = &LentUpload, GenerateMips = &LentMips, Bind = &LentBind, Unbind = &LentUnbind, DropImage = &LentDrop,
            DropNow = &LentDropNow, Readback = &LentReadback, DropBuffer = &LentDropBuffer, Submit = &LentSubmit, Wait = &LentWait,
            Read = &LentRead, HasStaging = &LentHasStaging, Stage = &LentStage, Tag = &LentTag, Cancel = &LentCancel, Send = &LentSend, Poll = &LentPoll,
        };
        return l;
    }

    private static HeadlessIds Ids(nint at) => ((VkBackend)GCHandle.FromIntPtr(at).Target!).Fake!;
    private static byte Yes(bool b) => b ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static long LentFrame(nint at) => Ids(at).Heap?.Frame ?? 0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte LentShares(nint at) => Yes(Ids(at).Heap is { SharesHost: true });

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static uint LentImage(nint at, ImageDescFfi* f, byte* label, nuint len, byte lastTry, byte* room)
    {
        string name = Encoding.UTF8.GetString(label, (int)len);
        if (Ids(at).Heap is not { } heap) return Ids(at).Make(name);
        uint id = heap.Create(new ImageDesc((ImageKind)f->Kind, (Format)f->Fmt, f->W, f->H, f->D, f->Mips, f->Layers, f->Samples, (ImageUse)f->Usage, name), lastTry != 0);
        *room = Yes(heap.NoRoom);
        return id;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static long LentWanted(nint at) => Ids(at).Heap?.Wanted ?? 0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static uint LentSampler(nint at, SamplerDescFfi* f) => Ids(at).Make(FakeName(new SamplerDesc((Filter)f->Min, (Filter)f->Mag, (MipMode)f->Mip, (Wrap)f->Wrap,
        f->Compare == SamplerUnset ? null : (CompareOp)f->Compare, f->Aniso, f->LodBias, f->WrapT == SamplerUnset ? null : (Wrap)f->WrapT)));

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte LentUpload(nint at, uint image, int mip, byte* bytes, nuint len)
        => Yes(Ids(at).Heap?.Upload(image, mip, Native.Bytes((nint)bytes, (int)len)) ?? true);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void LentMips(nint at, uint image) => Ids(at).Heap?.GenerateMips(image);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static ulong LentBind(nint at, uint image, uint sampler) => Ids(at).Heap?.Bind(image, sampler) ?? 0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void LentUnbind(nint at, ulong handle) => Ids(at).Heap?.Unbind((uint)handle);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void LentDrop(nint at, uint image) => Ids(at).Heap?.Destroy(image);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void LentDropNow(nint at, uint image, ulong handle) => Ids(at).Heap?.DestroyNow(image, (uint)handle);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static uint LentReadback(nint at, long want, long least, long* got)
    {
        long bytes = 0;
        uint id = Ids(at).Heap?.Readback(want, least, out bytes) ?? 0;
        *got = bytes;
        return id;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void LentDropBuffer(nint at, uint buffer) => Ids(at).Heap?.Free(buffer);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte LentSubmit(nint at, byte* list, nuint len) => Yes(Ids(at).Heap is { } h && h.Submit(Native.Bytes((nint)list, (int)len)));

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte LentWait(nint at) => Yes(Ids(at).Heap is { } h && h.Wait());

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte LentRead(nint at, uint buffer, long offset, byte* to, nuint len)
        => Yes(Ids(at).Heap is { } h && h.Read(buffer, offset, Native.Room((nint)to, (int)len)));

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte LentHasStaging(nint at, long bytes) => Yes(Ids(at).Heap is { } h && h.HasStaging(bytes));

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte LentStage(nint at, uint image, int mip, byte* bytes, nuint len)
        => Yes(Ids(at).Heap is { } h && h.Stage(image, mip, Native.Bytes((nint)bytes, (int)len)));

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void LentTag(nint at, uint tag) => Ids(at).Heap?.Tag(tag);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void LentCancel(nint at, uint image) => Ids(at).Heap?.Cancel(image);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static nuint LentSend(nint at, uint* refused, nuint cap)
    {
        var tags = new List<uint>();
        Ids(at).Heap?.Send(tags);
        return Handed(tags, refused, cap);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static nuint LentPoll(nint at, uint* done, nuint cap)
    {
        var tags = new List<uint>();
        Ids(at).Heap?.Poll(tags);
        return Handed(tags, done, cap);
    }

    private static nuint Handed(List<uint> tags, uint* to, nuint cap)
    {
        if (tags.Count > (int)cap) throw new InvalidOperationException($"{tags.Count} tags at once, for a call that takes {cap}");
        for (int i = 0; i < tags.Count; i++) to[i] = tags[i];
        return (nuint)tags.Count;
    }

    private static string FakeName(in SamplerDesc d)
        => $"smp {d.Min}/{d.Mag}/{d.Mip}/{d.Wrap}{(d.WrapT is { } t ? $"-{t}" : "")}{(d.Compare is { } c ? $"/{c}" : "")}";
}
