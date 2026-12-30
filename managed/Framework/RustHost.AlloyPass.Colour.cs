using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>One set-0 declaration of a colour program, matching <c>cx_alloy::colour::PlanEntry</c> (12 bytes): its
/// binding, class (0 uniform, 1 storage, 2 storage image, 3 sampled), kind within the class (the shim's
/// <c>VkUboKind</c> / <c>VkSsboKind</c> / <c>DecalImage</c> / <c>VkSampledKind</c>, same order), its type's stand-in
/// (<c>VkStandInKind</c>), flags (1: a <c>*Shadow</c> type), the engine unit of a <c>texUnit</c><i>n</i>, and which of the
/// program's declarations (<see cref="VkProgramText.Opaques"/>) it is.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyPlanEntry
{
    public uint Binding;
    public byte Class, Kind, StandIn, Flags;
    public ushort Unit, Decl;

    public const byte Uniform = 0, Storage = 1, Image = 2, Sampled = 3;
    public const byte Shadow = 1;
}

/// <summary>The kinds a program's plan reads, a bit each (a call's programs or'ed together), matching
/// <c>cx_alloy::colour::Reads</c> (24 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyReads
{
    public ulong Sampled;
    public uint Ubo, Ssbo;
    /// <summary>1 when a program reads a storage image.</summary>
    public uint Images;
    private uint _pad;

    public void Add(in RustAlloyReads o)
    {
        Sampled |= o.Sampled;
        Ubo |= o.Ubo;
        Ssbo |= o.Ssbo;
        Images |= o.Images;
    }
}

/// <summary>The frame's uniform blocks by <c>VkUboKind</c>.</summary>
[InlineArray(8)]
internal struct RustAlloyUboKinds { private BufferBinding _e; }

/// <summary>The frame's storage blocks by <c>VkSsboKind</c>.</summary>
[InlineArray(12)]
internal struct RustAlloySsboKinds { private BufferBinding _e; }

/// <summary>The frame's sampled images by <c>VkSampledKind</c>.</summary>
[InlineArray(35)]
internal struct RustAlloySampledKinds { private ImageBinding _e; }

/// <summary>The stand-ins by <c>VkStandInKind</c>.</summary>
[InlineArray(8)]
internal struct RustAlloyStandIns { private ImageBinding _e; }

/// <summary>The frame's resources by kind, matching <c>cx_alloy::colour::FrameBinds</c> (1192 bytes; checked against
/// <c>cxrs_alloy_colour_abi_size</c> by <c>SkyStage.SelfCheck</c>), filled by <c>AlloyRenderer.VkRustBinds</c>. A null
/// entry is a resource not live this frame: the bind takes the zero buffer or the stand-in, except the pass and
/// engine blocks, which a program that reads them cannot draw without.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFrameBinds
{
    public RustAlloyUboKinds Ubo;
    public RustAlloySsboKinds Ssbo;
    public RustAlloySampledKinds Sampled;
    public RustAlloyStandIns StandIn;
    public ImageId Decal, DecalSurf, DecalNrm, DecalPbr;
    public SamplerId Shadow;
    private uint _pad;
}

/// <summary>Which draws have a missing pipeline built on the spot (<c>cx_alloy::colour::program::Waits</c>): all of them, those nothing
/// stands in for, none.</summary>
internal enum DrawWaits : byte { All, Bare, None }

/// <summary>The colour machinery's exports (<c>rust/cx_ffi/src/alloy/pass_colour.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern ulong cxrs_alloy_colour_prog_add(nint dev, ulong handle);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_colour_waits(DrawWaits which);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern ulong cxrs_alloy_colour_unheard(nint dev);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_colour_follow(nint dev, ulong old, ulong next);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_colour_drawn(nint dev, ulong h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_alloy_colour_own(RustAlloyPlanEntry* plan, nuint nPlan, int* units, nuint nUnits, ImageBinding* own, nuint nOwn,
                                                       ImageBinding* output, nuint cap);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_colour_prog_remove(nint dev, ulong h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_colour_abi_size(byte which);
}
