using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>One image id per post role (<c>cx_alloy::post::role</c>).</summary>
[InlineArray(18)]
internal struct RustAlloyPostRoleImages
{
    private uint _element0;
}

/// <summary>A post draw's images by role and the samplers they are read through, matching
/// <c>cx_alloy::post::PostImages</c> (96 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyPostImages
{
    public RustAlloyPostRoleImages Image;
    public uint Linear, Nearest, Repeat;
    public uint StandIn2D, StandIn3D;
    /// <summary>1: <c>uHist</c> is read filtered.</summary>
    public uint HistLinear;
}

/// <summary>The resolve's pushed scalars, matching <c>cx_alloy::resolve::ResolvePush</c> (60 bytes) and, member for
/// member, the push tail <c>PostChainVk</c> declares for <c>cx_resolve_f</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyResolvePush
{
    public int SkyRaw, SkyBare, SkyCover, SkyFogged;
    public float Strength;
    public int Mode;
    public float Knee, Exposure, AcesMix;
    public float Dither;
    public int Viz, OverlayOn, GlowOn;
    public float Gamma, Vibrance;
}

/// <summary>One frame's resolve, matching <c>cx_alloy::resolve::ResolveFrame</c> (448 bytes; checked against
/// <c>cxrs_alloy_resolve_abi_size</c> by <c>PostChainVk.SelfCheck</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyResolveFrame
{
    public Matrix4x4 InvVp, VFogVp;
    public Vector4 LutScale, LutBias, LutPrevScale, LutPrevBias;
    public Vector4 VFog;
    public Vector3 Eye;
    public float SkyBand;
    public Vector2 GlowUv;
    public RustAlloyResolvePush Push;
    public uint Seq;
    public int RectX, RectY, RectW, RectH;
    public BufferBinding Engine;
    public RustAlloyPostImages Images;
    public uint Impulses, Into;
    public byte Fmt, Load, LastTry;
    private byte _p0, _p1, _p2, _p3, _p4;
}

/// <summary>What a resolve record answers, matching <c>cx_alloy::resolve::ResolveOut</c> (12 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyResolveOut
{
    public byte Status, Need, Skipped;
    private byte _p0;
    public int Bytes, Binds;
}

/// <summary>The resolve's exports (<c>rust/cx_ffi/src/alloy/pass_resolve.rs</c>) and the post roles.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_RESOLVE</c>; its one slot is 0.</summary>
    internal const byte PassResolve = 30;

    /// <summary><c>cx_alloy::post::role</c>: the index of each role's image in <see cref="RustAlloyPostImages.Image"/>.</summary>
    internal const int PostRoleSrc = 0, PostRoleBloom = 1, PostRoleDepth = 2, PostRoleNoise = 3, PostRoleHist = 4,
                       PostRoleVel = 5, PostRoleReact = 6, PostRoleWx = 7, PostRoleGlow = 8, PostRoleLut = 9,
                       PostRoleLutPrev = 10, PostRoleMask = 11, PostRoleEdges = 12, PostRoleArea = 13,
                       PostRoleSearch = 14, PostRoleWeights = 15, PostRoleVFogVol = 16, PostRoleOverlay = 17;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_resolve_record(nint dev, RustAlloyResolveFrame* frame, RustAlloyResolveOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_resolve_abi_size(byte which);
}
