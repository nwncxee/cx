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
/// <c>cx_alloy::frame::fill::LitTerms</c> (448 bytes): each the uniform of its name.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyLitTerms
{
    public Matrix4x4 CoverVp, SkyVp;
    public Vector4 Material, Weather, WeatherLook, SnowLook, SnowLight, SnowPom;
    public Vector4 CoverLayer, WxEdge, WxRun, TrackBounds, CoverEsm;
    public Vector4 WxMapXf, WxMapP, SkyTerm;
    public Vector4 SnowArea, SnowMapXf, SnowForm;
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
    public static uint Kind => 30;
    public Matrix4x4 InvVp, PrevVp;
    public Vector3 Eye;
    public int Frame, Main, Fresh, ViewW, ViewH, Overlay;
}

/// <summary>One member of a loose uniform block: its name, byte offset, size, (for an array) the stride of its elements, and
/// whether GLSL declares it of an integer kind (<c>int</c>, <c>uint</c>, <c>bool</c> and their vectors).</summary>
internal readonly record struct LooseMember(string Name, int Offset, int Bytes, int Stride, bool Ints = false)
{
    /// <summary>The members of <paramref name="loose"/> where <paramref name="reflected"/> places them, in the translator's order;
    /// one the module dropped is left out, and an array's stride is its size per element.</summary>
    internal static LooseMember[] Of(IReadOnlyList<VkLoose> loose, Dictionary<string, (int Offset, int Size)> reflected)
    {
        var members = new List<LooseMember>(reflected.Count);
        foreach (VkLoose u in loose)
            if (reflected.TryGetValue(u.Name, out var m))
                members.Add(new LooseMember(u.Name, m.Offset, m.Size, RustHost.P16LooseArrayStride(m.Size, u.Count), RustHost.P16LooseIsIntKind(u.Type)));
        return members.ToArray();
    }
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
    /// <summary>The block of a program of Rust's table, for its fills (<c>cx_alloy::reflect::Loose::of</c>); 0 for one the device
    /// does not hold. Cold: once per program.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern ulong cxrs_alloy_loose_of(nint dev, ulong prog);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_alloy_loose_laid_out(byte* label, nuint labelLen, byte* declared, nuint declaredLen, byte* first, nuint firstLen,
                                                          byte* fragment, nuint fragmentLen);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_alloy_loose_members(nint key, ulong h, RustP16GlslBuf* members);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_loose_abi_size(byte which);

    /// <summary>The layout of a loose block no program of the table has, for a check's fills in Rust; 0 when refused.</summary>
    internal static ulong LooseAdd(nint dev, string label, LooseMember[] members, int bytes)
    {
        var names = new List<byte>();
        RustAlloyLooseField[] fields = LooseFields(members, names);
        byte[] blob = names.ToArray(), said = Encoding.UTF8.GetBytes(label);
        fixed (byte* pn = blob, pl = said)
        fixed (RustAlloyLooseField* pf = fields)
            return cxrs_alloy_loose_add(dev, pl, (nuint)said.Length, pn, (nuint)blob.Length, pf, (nuint)fields.Length, (nuint)bytes);
    }

    /// <summary>The loose block of a program a check holds and no device does, laid out from its modules as the table's are; 0 when
    /// refused. Either module may be null.</summary>
    internal static ulong LooseLaidOut(string label, IReadOnlyList<VkLoose> loose, byte[]? first, byte[]? fragment)
    {
        var lines = new StringBuilder();
        foreach (VkLoose u in loose) lines.Append(u.Type).Append('\t').Append(u.Name).Append('\t').Append(u.Array).Append('\n');
        byte[] l = Encoding.UTF8.GetBytes(label), d = Encoding.UTF8.GetBytes(lines.ToString());
        fixed (byte* pl = l, pd = d, pv = first, pf = fragment)
            return cxrs_alloy_loose_laid_out(pl, (nuint)l.Length, pd, (nuint)d.Length, pv, (nuint)(first?.Length ?? 0), pf, (nuint)(fragment?.Length ?? 0));
    }

    /// <summary>A loose block's members as Rust takes them, their names appended to <paramref name="names"/>.</summary>
    private static RustAlloyLooseField[] LooseFields(LooseMember[] members, List<byte> names)
    {
        var fields = new RustAlloyLooseField[members.Length];
        for (int i = 0; i < members.Length; i++)
        {
            LooseMember m = members[i];
            int at = names.Count;
            names.AddRange(Encoding.UTF8.GetBytes(m.Name));
            fields[i] = new RustAlloyLooseField
            {
                NameAt = (uint)at, NameLen = (uint)(names.Count - at), Offset = m.Offset, Bytes = m.Bytes, Stride = m.Stride, Ints = m.Ints ? 1u : 0u,
            };
        }
        return fields;
    }

    /// <summary>The members of block <paramref name="h"/>, by name. Cold: a check, a line of the log, a pass that writes two
    /// members of its own.</summary>
    internal static LooseMember[] LooseMembers(nint key, ulong h) => LooseMembers(key, h, out _);

    /// <summary>The same with the block's size.</summary>
    internal static LooseMember[] LooseMembers(nint key, ulong h, out int bytes)
    {
        RustP16GlslBuf buf = default;
        bytes = (int)cxrs_alloy_loose_members(key, h, &buf);
        byte[] b = TakeP16GlslBytes(buf);
        int pos = 0;
        var members = new LooseMember[ReadPackU32(b, ref pos)];
        for (int i = 0; i < members.Length; i++)
            members[i] = new LooseMember(ReadPackStr(b, ref pos), (int)ReadPackU32(b, ref pos), (int)ReadPackU32(b, ref pos), (int)ReadPackU32(b, ref pos),
                                         ReadPackU32(b, ref pos) != 0);
        return members;
    }
}
