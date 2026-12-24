using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy.Db;

/// <summary>The bridge to the decode, which is Rust's (<c>cx_core::graphics::tex_decode</c>): a file's bytes and what is asked of
/// them in, a picture out.</summary>
internal static unsafe class TexDecode
{
    /// <summary>What a decode is asked for beside the bytes; the bits are the FFI's.</summary>
    [Flags]
    internal enum Ask : uint
    {
        None = 0, Plt = 1, Tga = 1 << 1, Preview = 1 << 2, Cuts = 1 << 3, EnvMap = 1 << 4, Data = 1 << 5, Punchthrough = 1 << 6, Mip = 1 << 7,
        Nearest = 1 << 8, Urgent = 1 << 9, Ripple = 1 << 10, Encode = 1 << 11, OwnTga = 1 << 12, Cut = 1 << 13,
    }

    [Flags]
    internal enum Is : uint
    {
        None = 0, Compressed = 1, GenMips = 1 << 1, Chained = 1 << 2, Tail = 1 << 3, Own = 1 << 4, Mean = 1 << 5, OverLayers = 1 << 6, StrayPixels = 1 << 7,
        /// <summary>There was no memory for it, which another try may find.</summary>
        Scarce = 1 << 8,
    }

    /// <summary>A line of text as Rust hands it over.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Line
    {
        private uint _len;
        private Bytes _at;

        [InlineArray(252)]
        private struct Bytes { private byte _b; }

        public override string ToString()
        {
            ReadOnlySpan<byte> at = _at;
            return Encoding.UTF8.GetString(at[..(int)_len]);
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct AskPod
    {
        public byte* Resref;
        public uint ResrefLen;
        public Ask Flags;
        public int GridX, GridY;
    }

    /// <summary>A picture: <see cref="Px"/> is the caller's until <see cref="Free"/>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Picture
    {
        public byte* Px;
        public long PxLen, Bytes;
        public int W, H, Levels, Channels;
        public uint GlFmt;
        public int FullW;
        public Is Flags;
        public System.Numerics.Vector3 Mean;
        public ushort PltLayers;
        public byte Cov, Holes, Graded;
        private byte _pad0, _pad1, _pad2;
        public Line CovWhy, Why;

        public readonly bool Has(Is f) => (Flags & f) != 0;
    }

    [DllImport("cxrs")]
    private static extern int cxrs_tex_decode(byte* raw, nuint rawLen, AskPod* ask, Picture* picture);
    [DllImport("cxrs")]
    private static extern void cxrs_tex_free(byte* px, ulong len);

    /// <summary>Decode <paramref name="raw"/>. False names why in <see cref="Picture.Why"/>, and nothing is held.</summary>
    internal static bool Run(ReadOnlySpan<byte> raw, string resref, Ask ask, int gridX, int gridY, out Picture made)
    {
        byte[] name = Encoding.ASCII.GetBytes(resref);
        fixed (byte* p = raw, n = name)
        fixed (Picture* to = &made)
        {
            var a = new AskPod { Resref = n, ResrefLen = (uint)name.Length, Flags = ask, GridX = gridX, GridY = gridY };
            return cxrs_tex_decode(p, (nuint)raw.Length, &a, to) != 0;
        }
    }

    [DllImport("cxrs")]
    private static extern int cxrs_tex_pictures_out();

    /// <summary>Pictures decoded and not given back: in jobs, as a rule.</summary>
    internal static int Out => cxrs_tex_pictures_out();

    /// <summary>Give back a picture's bytes, with the length they came with. Null is nothing.</summary>
    internal static void Free(byte* px, long len) => cxrs_tex_free(px, (ulong)len);
}
