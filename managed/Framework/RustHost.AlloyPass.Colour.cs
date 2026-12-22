using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>One set-0 declaration of a colour program, matching <c>cx_alloy::colour::PlanEntry</c> (8 bytes): its
/// binding, class (0 uniform, 1 storage, 2 storage image, 3 sampled), kind within the class (the shim's
/// <c>VkUboKind</c> / <c>VkSsboKind</c> / <c>DecalImage</c> / <c>VkSampledKind</c>, same order), its type's stand-in
/// (<c>VkStandInKind</c>) and flags (1: a <c>*Shadow</c> type).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyPlanEntry
{
    public uint Binding;
    public byte Class, Kind, StandIn, Flags;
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

/// <summary>The frame's uniform arena lent to one record, matching <c>cx_alloy::colour::ArenaView</c> (32 bytes):
/// the record stages its blocks from <c>Used</c> and uploads <c>[From, Used)</c>; <c>Used</c> comes back past them.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyArena
{
    public byte* Bytes;
    public int Cap, From, Used, Align;
    public BufferId Buffer;
    private uint _pad;
}

/// <summary>The colour machinery's exports (<c>rust/cx_ffi/src/alloy/pass_colour.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern ulong cxrs_alloy_colour_prog_add(nint dev, uint vs, uint fs, RustAlloyPlanEntry* plan, nuint n,
                                                            byte* label, nuint labelLen);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_colour_prog_remove(nint dev, ulong h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_colour_abi_size(byte which);
}
