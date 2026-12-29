using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One draw of the post chain's own programs, matching <c>cx_alloy::post_aux::AuxFrame</c> (272 bytes). A
/// program writes the terms it declares.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyPostAuxFrame
{
    /// <summary><c>uVFogVp</c>; read only where <see cref="VFog"/>.X is not 0.</summary>
    public Matrix4x4 VFogVp;
    public Vector4 VFog, Focus, Coc;
    /// <summary><c>uRenderSize</c> and <c>uSize</c>.</summary>
    public Vector2 Size;
    /// <summary><c>uJitterPx</c> and <c>uJitterUv</c>.</summary>
    public Vector2 Jitter;
    public Vector2 DepthLin;
    public float Blend;
    public int Upsample;
    public uint Seq;
    public int RectX, RectY, RectW, RectH;
    public RustAlloyPostImages Images;
    public uint Into;
    /// <summary>A <c>RustHost.PostAux*</c> slot.</summary>
    public byte Slot;
    public byte Fmt, Load, LastTry;
    private int _pad;
}

/// <summary>The post chain's own programs' exports (<c>rust/cx_ffi/src/alloy/pass_post_aux.rs</c>).</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_POST_AUX</c>.</summary>
    internal const byte PassPostAux = 31;
    /// <summary><c>cx_alloy::post_aux::SLOT_*</c>.</summary>
    internal const byte PostAuxTaa = 0, PostAuxCover = 1, PostAuxSkyFog = 2, PostAuxDofSky = 3, PostAuxMovie = 4, PostAuxOpaque = 5,
                        PostAuxSteadyDepth = 6;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_post_aux_record(nint dev, RustAlloyPostAuxFrame* frame, RustAlloyResolveOut* output);
    /// <summary>Whether program <paramref name="slot"/> can draw into one <paramref name="fmt"/> target now: 0,
    /// <see cref="SkipStands"/> or <see cref="SkipWaits"/>. Creates pipelines and logs, so no
    /// <c>SuppressGCTransition</c>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_post_aux_ready(nint dev, byte slot, byte fmt);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_post_aux_abi_size();
}
