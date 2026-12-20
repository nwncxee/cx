using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>The <c>CxCull</c> block's 356 bytes as <c>cx_alloy::cull::CullBlock</c> lays them out: the shim's own
/// <c>CullBlock</c>, which <c>CullBlock.Pin</c> holds against the GLSL and against <c>cxrs_alloy_cull_abi</c>, bit for bit.</summary>
[InlineArray(89)]
internal struct RustAlloyCullBlock { private uint _e; }

/// <summary>Per phase: one buffer id each for the prepass, colour, retest and mirror sets.</summary>
[InlineArray(4)]
internal struct RustAlloyCullPhases { private uint _e; }

/// <summary>What the cull site stages for a frame, matching <c>cx_alloy::cull::StageArgs</c> (184 bytes): the knob
/// values as the shim read them and the frame's view.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCullStage
{
    public Matrix4x4 Vp;
    public Vector3 Eye;
    public float LodScale;
    public Vector3 FogOrigin;
    public float FogOpaque;
    public float LodPx, Px1, Px2, Bias, SmallPx, HlodDist;
    public int DrawN, Groups, CompactBelow, NoSortFrom, NoSortTo, SortEnd;
    public float CharPx1, CharPx2;
    /// <summary>The fog bank's inputs (<c>uFogBank</c>), filled by <c>SceneFog.CullBankInputs</c>.</summary>
    public float FogStart, FogEnd, Haze, ToPlayer, Intensity, Top;
    public byte LodOn, Hlod, Radial, FogCull;
    public byte CharsOn, PlayerFull, VfogOn, FogOn;
}

/// <summary>One colour-cull operation's inputs, matching <c>cx_alloy::cull::CullArgs</c> (484 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCullArgs
{
    public RustAlloyCullBlock Block;
    public Matrix4x4 Vp;
    public Vector3 Eye;
    public float ClipZ, LodScale;
    public int Groups, DrawN, SphereSlots, BoxN, SrcVer, DirtyFrom, Phase, W, H;
    public uint Depth;
    public byte Op, LastTry, Flags;
    private byte _pad;
}

/// <summary>The records an operation reads, matching <c>cx_ffi::alloy::pass_cull::CullData</c> (80 bytes): the staged
/// draws, bounds and tight boxes in bytes, and the bound slots that moved since each ring slot was published.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyCullData
{
    public byte* Src;
    public nuint SrcLen;
    public byte* Sph;
    public nuint SphLen;
    public byte* Boxes;
    public nuint BoxesLen;
    public int* Prev;
    public nuint PrevN;
    public int* Curr;
    public nuint CurrN;
}

/// <summary>The colour cull's published state, matching <c>cx_alloy::cull::CullView</c> (72 bytes): the buffers the
/// passes draw from and the flags the frame branches on.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCullView
{
    public uint Sph, Boxes;
    public int SphSlots;
    public RustAlloyCullPhases Cmd, Slot, Cnt;
    public byte Ran, RetestPending, Failed, MirrorAsked, Ready;
    private byte _p0, _p1, _p2;
    private int _p3;
}

/// <summary>What a colour-cull operation answers, matching <c>cx_alloy::cull::CullOut</c> (96 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyCullOut
{
    public byte Status, Need, Ok;
    private byte _p0;
    public int Bytes, Binds;
    private int _p1;
    public long Room;
    public RustAlloyCullView View;
}

/// <summary>The colour cull's exports (<c>rust/cx_ffi/src/alloy/pass_cull.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_CULL</c>: its four stages load through <c>cxrs_alloy_program_load</c>.</summary>
    internal const byte PassCull = 50;
    /// <summary><c>cx_alloy::cull</c>'s stage slots.</summary>
    internal const byte CullSlotCull = 0, CullSlotSort = 1, CullSlotHiZFirst = 2, CullSlotHiZ = 3;
    /// <summary><c>cx_alloy::cull</c>'s operations: the frame's, then the on-device check's fixture steps.</summary>
    internal const byte CullOpEnsure = 0, CullOpFrame = 1, CullOpRetest = 2, CullOpColour = 3, CullOpMirror = 4,
                        CullOpHiZ = 5, CullOpPublish = 6, CullOpFixUpload = 7, CullOpFixPhase = 8, CullOpFixReduce = 9,
                        CullOpFixPyramid = 10, CullOpFixAsk = 11, CullOpFixClear = 12;
    /// <summary><c>cx_alloy::cull</c>'s flags.</summary>
    internal const byte CullOcclude = 1, CullRetest = 2, CullPublish = 4, CullFull = 8, CullFirst = 16, CullStale = 32,
                        CullDropMirror = 64;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_cull_stage(RustAlloyCullStage* args, RustAlloyCullBlock* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_cull_record(nint dev, RustAlloyCullArgs* args, RustAlloyCullData* data,
                                                       RustAlloyCullOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_cull_follow(nint dev, uint pyr, int* seen);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_cull_fail(nint dev, RustAlloyCullView* view);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_cull_abi(byte which);
}
