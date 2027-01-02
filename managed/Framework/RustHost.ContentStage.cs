using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy;

namespace CX.Framework;

/// <summary>A content stage handed to Rust for translation (<c>TranslateIn</c>, <c>cx_ffi/src/alloy/content_stage.rs</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustShdTranslateIn
{
    public RustShdText Resref, Env, Defs, Ahead, Partner, Vertex;
    public int Version, Revision;
    public uint Flags;
}

/// <summary>A content stage's translation in Rust (<c>cx_core::alloy::shader::content</c>) over a reader the caller gives.
/// Any thread; the reader runs on the caller's.</summary>
public static unsafe partial class RustHost
{
    private const uint ShdInFragment = 1, ShdInSky = 2, ShdInModelView = 4, ShdInVertex = 8;   // not-an-offset: flags

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_shd_translate(RustShdTranslateIn* args, delegate* unmanaged[Cdecl]<nint, byte*, nuint, void*, void> ask,
                                                  nint ctx, RustP16GlslBuf* outHalf);

    /// <summary>Stage <paramref name="resref"/> translated: <see cref="ContentStage.Translate"/> says what each argument is.</summary>
    internal static ContentStage.Result ShdTranslate(string resref, bool fragment, Func<string, string?> chain, string env, string defs, string ahead,
                                                     int version, int revision, ContentStage.Result? vertex, string partner, bool sky, bool modelView)
    {
        byte[] r = Encoding.UTF8.GetBytes(resref), e = Encoding.UTF8.GetBytes(env), d = Encoding.UTF8.GetBytes(defs),
               a = Encoding.UTF8.GetBytes(ahead), q = Encoding.UTF8.GetBytes(partner), v = vertex == null ? [] : PackHalf(vertex);
        var ask = new ShdAsk(chain);
        GCHandle h = GCHandle.Alloc(ask);
        RustP16GlslBuf buf = default;
        try
        {
            fixed (byte* rp = r) fixed (byte* ep = e) fixed (byte* dp = d) fixed (byte* ap = a) fixed (byte* qp = q) fixed (byte* vp = v)
            {
                var args = new RustShdTranslateIn
                {
                    Resref = Lend(rp, r), Env = Lend(ep, e), Defs = Lend(dp, d), Ahead = Lend(ap, a), Partner = Lend(qp, q), Vertex = Lend(vp, v),
                    Version = version, Revision = revision,
                    Flags = (fragment ? ShdInFragment : 0) | (sky ? ShdInSky : 0) | (modelView ? ShdInModelView : 0) | (vertex != null ? ShdInVertex : 0),
                };
                cxrs_shd_translate(&args, &ShdAskThunk, GCHandle.ToIntPtr(h), &buf);
            }
        }
        finally { h.Free(); }
        byte[] packed = TakeP16GlslBytes(buf);
        ask.Thrown?.Throw();
        ShdRethrow();
        return ReadHalf(packed);
    }

    /// <summary>What a fragment half takes of its vertex half: its lanes, then its own varyings.</summary>
    private static byte[] PackHalf(ContentStage.Result half)
    {
        var to = new List<byte>();
        void Word(uint n)
        {
            Span<byte> b = stackalloc byte[4];
            BinaryPrimitives.WriteUInt32LittleEndian(b, n);
            to.AddRange(b);
        }
        void Str(string s)
        {
            byte[] b = Encoding.UTF8.GetBytes(s);
            Word((uint)b.Length);
            to.AddRange(b);
        }
        Word((uint)half.Params.Length);
        foreach (ContentStage.Param p in half.Params) { Str(p.Name); Word((uint)p.Kind); Word((uint)p.Lane); }
        Word((uint)half.Outputs.Count);
        foreach (string o in half.Outputs) Str(o);
        return to.ToArray();
    }

    /// <summary>Parameter lanes as Rust packs them.</summary>
    private static ContentStage.Param[] ReadParams(byte[] from, ref int pos)
    {
        var all = new ContentStage.Param[ReadPackU32(from, ref pos)];
        for (int i = 0; i < all.Length; i++)
        {
            string name = ReadPackStr(from, ref pos);
            var kind = (ContentStage.ParamKind)ReadPackU32(from, ref pos);
            all[i] = new ContentStage.Param(name, kind, (int)ReadPackU32(from, ref pos));
        }
        return all;
    }

    private static ContentStage.Result ReadHalf(byte[] from)
    {
        int pos = 0;
        var r = new ContentStage.Result { Params = ReadParams(from, ref pos) };
        for (uint n = ReadPackU32(from, ref pos); n > 0; n--) r.Outputs.Add(ReadPackStr(from, ref pos));
        uint facts = ReadPackU32(from, ref pos);
        bool Is(int bit) => (facts >> bit & 1) != 0;
        string refused = ReadPackStr(from, ref pos);
        r.Refused = Is(0) ? refused : null;
        (r.Cuts, r.ReadsPlt, r.ReadsLights, r.Post, r.AlphaPost) = (Is(1), Is(2), Is(3), Is(4), Is(5));
        (r.UnlitPost, r.SetsAlpha, r.WritesDepth, r.SelfIllum, r.NoKeyhole) = (Is(6), Is(7), Is(8), Is(9), Is(10));
        (r.Ao, r.PastSurface) = (Is(11), Is(13));
        r.Kinds = (Is(12) ? SurfaceKind.Cloth : 0) | (Is(14) ? SurfaceKind.Skin : 0) | (Is(15) ? SurfaceKind.Strand : 0);
        r.Host = ReadPackStr(from, ref pos);
        for (uint n = ReadPackU32(from, ref pos); n > 0; n--) r.Notes.Add(ReadPackStr(from, ref pos));
        return r;
    }
}
