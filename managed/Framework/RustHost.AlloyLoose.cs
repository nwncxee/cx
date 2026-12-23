using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Graphics.Rhi;

namespace CX.Framework;

/// <summary>What one bind of a world program has of its own, matching <c>cx_alloy::frame::fill::BindTerms</c> (144 bytes;
/// checked by <c>SkyStage.SelfCheck</c>). Compared byte for byte with the program's last, so it has no padding.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyBindTerms
{
    /// <summary><c>uVP</c>, <c>uLightVolMap</c>, <c>uHlColor</c> (under <see cref="HasHl"/>).</summary>
    public Matrix4x4 Vp;
    public Vector4 LightVolMap, HlColour;
    public float MirrorZ;
    public int Viz, LightRec, LightVolLive, DisplayBlend, FbBound, Oit;
    /// <summary><c>uCapture</c>: 0 the screen, 1 the probe, 2 the planar mirror.</summary>
    public int Capture;
    public int LmMoverOff, CastDither;
    /// <summary>A <c>RustHost.Fill*</c>.</summary>
    public uint Kind;
    public uint HasHl;
}

/// <summary>What a pass's lit binds share past <see cref="RustAlloyFeatTerms"/>, matching
/// <c>cx_alloy::frame::fill::LitTerms</c> (400 bytes): each the uniform of its name.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLitTerms
{
    public Matrix4x4 CoverVp, SkyVp;
    public Vector4 Material, Weather, WeatherLook, SnowLook, SnowLight, SnowPom;
    public Vector4 CoverLayer, WxEdge, WxRun, TrackBounds, CoverEsm;
    public Vector4 WxMapXf, WxMapP, SkyTerm;
    public Vector2 DecalZ, LightOcc;
    public float AoCutout, AoMapOff, WxCache;
    public int SsaoHalf, Cubes, LmPages, LmMovers;
    private int _pad;
}

/// <summary>A native stage's frame terms (<c>cxInvVp</c>, <c>cxFrame</c> ...), matching
/// <c>cx_alloy::frame::feat::NativeTerms</c> (164 bytes); for one of the stage's own passes, all it takes besides the engine's
/// state.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyNativeTerms : IRustEffect
{
    public static uint Kind => 28;
    public Matrix4x4 InvVp, PrevVp;
    public Vector3 Eye;
    public int Frame, Main, Fresh, ViewW, ViewH, Overlay;
}

/// <summary>One member of a loose block, matching <c>cx_alloy::reflect::LooseField</c> (24 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLooseField
{
    public uint NameAt, NameLen;
    public int Offset, Bytes, Stride;
    public uint Ints;
}

/// <summary>The world programs' loose blocks (<c>rust/cx_ffi/src/alloy/frame_fill.rs</c>). Game thread only; <c>key</c> is the
/// device's handle, 0 for a check's.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::frame::fill::kind</c>.</summary>
    internal const uint FillUnlit = 0, FillLit = 1, FillCaster = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_alloy_loose_add(nint dev, byte* label, nuint labelLen, byte* names, nuint namesLen,
                                                     RustAlloyLooseField* fields, nuint n, nuint bytes);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_loose_remove(nint key, ulong h);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int cxrs_alloy_loose_stage(nint key, ulong h, RustAlloyBindTerms* bind, RustAlloyFeatTerms* feat,
                                                      RustAlloyLitTerms* lit, RustAlloyNativeTerms* native, int reuse);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_alloy_loose_mismatch_first(byte* name, nuint len);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_loose_abi_size(byte which);

    /// <summary>The layout of a program's loose block, for its fills in Rust; 0 when refused. Cold: once per program.</summary>
    internal static ulong LooseAdd(nint dev, string label, LooseBlock.Member[] members, int bytes)
    {
        var names = new List<byte>();
        RustAlloyLooseField[] fields = LooseFields(members, names);
        byte[] blob = names.ToArray(), said = Encoding.UTF8.GetBytes(label);
        fixed (byte* pn = blob, pl = said)
        fixed (RustAlloyLooseField* pf = fields)
            return cxrs_alloy_loose_add(dev, pl, (nuint)said.Length, pn, (nuint)blob.Length, pf, (nuint)fields.Length, (nuint)bytes);
    }

    /// <summary>A loose block's members as Rust takes them, their names appended to <paramref name="names"/>.</summary>
    private static RustAlloyLooseField[] LooseFields(LooseBlock.Member[] members, List<byte> names)
    {
        var fields = new RustAlloyLooseField[members.Length];
        for (int i = 0; i < members.Length; i++)
        {
            LooseBlock.Member m = members[i];
            int at = names.Count;
            names.AddRange(Encoding.UTF8.GetBytes(m.Name));
            fields[i] = new RustAlloyLooseField
            {
                NameAt = (uint)at, NameLen = (uint)(names.Count - at), Offset = m.Offset, Bytes = m.Bytes, Stride = m.Stride, Ints = m.Ints ? 1u : 0u,
            };
        }
        return fields;
    }

    /// <summary>Is this the first mismatched write into a member called <paramref name="name"/>, by either side's fills?
    /// Cold: a mismatch is a bug or an author's retyped member.</summary>
    internal static bool LooseMismatchFirst(string name)
    {
        byte[] b = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = b) return cxrs_alloy_loose_mismatch_first(p, (nuint)b.Length) != 0;
    }
}
