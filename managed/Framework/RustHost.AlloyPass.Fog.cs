using System.Numerics;
using System.Runtime.InteropServices;
using CX.Rhi;

namespace CX.Framework;

/// <summary>One frame's volumetric fog inputs, matching <c>cx_alloy::fog::FogFrame</c> (312 bytes; checked against
/// <c>cxrs_alloy_fog_abi_size</c> by <c>FogVolume.SelfCheck</c>). Matrices row-major, colours LINEAR unless named display.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFogFrame
{
    public Matrix4x4 View, VpClean;
    public Vector3 Origin;
    public float Far;
    /// <summary>Display.</summary>
    public Vector3 FogColor;
    public float FogStart;
    public Vector3 Diffuse;
    public float FogEnd;
    public Vector3 AreaAmbient;
    public float Intensity;
    public Vector3 Sky;
    public float Rain;
    public Vector3 StormTint;
    public float SunScale;
    public Vector3 FlashFog;
    public float SunDim;
    public Vector2 Wind;
    public float FlashNow;
    public int Vw, Vh, W, H, D, TilesW, TilesH;
    public long NowTicks, TickFreq;
    public byte Runs, Enabled, Main, LightingOn, FogOn, Interior, Blind, Night, HasDiffuse, HaveSky, Radial, OutsideDark, LastTry;
    private byte _p0, _p1, _p2;
}

/// <summary>One build's terms as both stages' loose blocks take them, matching <c>cx_alloy::fog::FogTerms</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFogTerms
{
    public int W, H, D;
    public float LogZ, Near, Far, Phase;
    /// <summary>The share of one whole rain the far veil carries, 0..1.</summary>
    public float Rain;
    public Matrix4x4 InvVp, PrevVp;
    public Vector3 Eye, Fwd, Origin, Ambient, Jit, Drift;
    /// <summary>Lamp glow, lamp shadows (0/1), large-lamp boost.</summary>
    public Vector3 Local;
    /// <summary>Haze, wall, start, end: the medium's extinction per metre and the wall's ramp, from the player.</summary>
    public Vector4 Medium;
    public Vector4 SkyColor, Sun;
    /// <summary>Last frame's near, its 1 / log z, the history's weight and its mode.</summary>
    public Vector4 PrevZ;
    public Vector2 Height, Noise;
    /// <summary>1: this build is the veil alone, no haze, no fog wall, no lamp gather.</summary>
    public uint Veil;
    /// <summary>The area's tile grid, tiles; zero when no tile is dark.</summary>
    public int TilesW, TilesH;
    /// <summary>1: the air past the grid's edge is dark too.</summary>
    public uint OutsideDark;
    /// <summary>The bank's floor, scale, height and top (<c>uVfBank</c>).</summary>
    public Vector4 Bank;
    /// <summary><c>vfog.aerial</c> (<c>uVfAerial</c>).</summary>
    public float Aerial;
}

/// <summary>What a fog begin answers, matching <c>cx_alloy::fog::FogBegin</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFogBegin
{
    public byte Status, Need;
    private byte _p0, _p1;
    public uint Cur, Prev, Total;
    public RustAlloyFogTerms Terms;
}

/// <summary>What a fog record answers, matching <c>cx_alloy::fog::FogOut</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFogOut
{
    public byte Status;
    private byte _p0, _p1, _p2;
    public int Bytes, Binds;
}

/// <summary>What a fogged pass reads, matching <c>cx_alloy::fog::FogView</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyFogView
{
    public long Epoch;
    public byte Built, Veil, History, CurA;
    public int D;
    public float NearZ, InvLog;
    public uint Total;
    private uint _pad;
    public Matrix4x4 Vp;
    public Vector3 Ambient;
    public float Day;
    public Vector4 Medium, Sun;
    /// <summary>The bank the last build took: floor, scale, height, top.</summary>
    public Vector4 Bank;
}

/// <summary>One stage's set 0 as the shim filled it, matching <c>cx_ffi::alloy::pass_fog::FogBindSet</c>.</summary>
/// <summary>SceneFog's sky inputs for the skyfade band (Rust <c>SceneSkyIn</c>): the author's display-space fog colour,
/// the volume's LINEAR horizon (read when <see cref="HasHorizon"/>), the staged LINEAR sky, the storm's tint and flash.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloySceneSkyIn
{
    public Vector3 Fog, Horizon, Sky, StormTint, FlashFog;
    public float SkyMix, StormStrength, FlashNow;
    public byte HasHorizon, HaveSky, Blind, Pad;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct RustAlloyFogBindSet
{
    public BufferBinding* Uniforms, Storage;
    public ImageBinding* Sampled, StorageImages;
    public uint Nu, Ns, Nt, Ni;

    /// <summary>What was filled of each array, while the caller's memory behind it lives.</summary>
    public readonly System.ReadOnlySpan<BufferBinding> UniformsFilled => new(Uniforms, (int)Nu);
    public readonly System.ReadOnlySpan<BufferBinding> StorageFilled => new(Storage, (int)Ns);
    public readonly System.ReadOnlySpan<ImageBinding> SampledFilled => new(Sampled, (int)Nt);
    public readonly System.ReadOnlySpan<ImageBinding> ImagesFilled => new(StorageImages, (int)Ni);
    /// <summary>The room of an image array while its count still says it, for a caller that fills it.</summary>
    public readonly System.Span<ImageBinding> SampledRoom => new(Sampled, (int)Nt);
    public readonly System.Span<ImageBinding> ImagesRoom => new(StorageImages, (int)Ni);
}

/// <summary>Bridge to the Rust volumetric fog (<c>rust/cx_alloy/src/fog</c>, exports in
/// <c>rust/cx_ffi/src/alloy/pass_fog.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::status::READY</c>: write the blocks from the begin's terms, then record.</summary>
    internal const byte PassReady = 5;
    /// <summary><c>cx_alloy::PASS_FOG</c>.</summary>
    internal const byte PassFog = 4;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_fog_begin(nint dev, RustAlloyFogFrame* frame, RustAlloyFogBegin* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_fog_record(RustAlloyFogBindSet* light, RustAlloyFogBindSet* sum, RustAlloyFogOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_fog_view(RustAlloyFogView* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_fog_prepare(RustAlloyFogFrame* frame, RustAlloyFogTerms* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_fog_grid_z(float far, float eyeToPlayer, float* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_fog_revoke();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_fog_forget_history();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_fog_set_history(byte on);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_fog_follow(nint dev, uint a, uint b, uint c, uint d, int* seen);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_fog_fixture(uint total, int d);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_alloy_fog_stats(int frames, byte enabled, int w, int h, int d, byte* buf, nuint cap);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_fog_abi_size(byte which);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_scene_fog_skyfade_tint(RustAlloySceneSkyIn* input, float* rgb);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_alloy_scene_fog_end_sky(float x, float y, float z, float w, float* mean);
}
