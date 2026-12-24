using System;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The bridge to the textures that move, which are Rust's (<c>cx_core::graphics::tex_motion</c>): a flipbook's sheet and
/// a ripple, each made on a decode worker, let go of by whoever holds it, and handed to the slot at the upload.</summary>
internal static unsafe class TexMotion
{
    /// <summary>The words of a ripple that distorts, as Rust lays them out.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Words
    {
        public int GridW, GridH, Angle;
        public float Amplitude, Speed;
    }

    /// <summary>A ripple's parts by address, good until the next call on it.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct View
    {
        public int W, H, GridW, GridH, Px, Sub;
        public uint Rng;
        public int Mip;
        public float Speed, Phase, Acc;
        public int Bytes;
        public float* Cur, Prev;
        public int* Dx, Dy;
        public byte* Src, Out;
    }

    /// <summary>A flipbook's whole picture. Null is none.</summary>
    internal readonly record struct Sheet(nint At)
    {
        public bool IsNull => At == 0;

        /// <summary>Of a picture <paramref name="fullW"/> texels wide, one cell of it <paramref name="w"/> by <paramref name="h"/>.</summary>
        public static Sheet Of(ReadOnlySpan<byte> px, int w, int h, int channels, int fullW, int numX, bool mip)
        {
            nint at;
            fixed (byte* p = px)
                if (cxrs_sheet_new(p, (nuint)px.Length, w, h, channels, fullW, numX, mip ? 1 : 0, &at) == 0) throw new OutOfMemoryException();
            return new Sheet(at);
        }

        /// <summary>Cell <paramref name="frame"/> as the device takes it, until the next one is asked for.</summary>
        public ReadOnlySpan<byte> Cell(int frame, out bool mip)
        {
            int len, m;
            byte* at = cxrs_sheet_cell(At, frame, &len, &m);
            mip = m != 0;
            return Native.Bytes((nint)at, len);
        }

        public ReadOnlySpan<byte> Pixels
        {
            get
            {
                if (IsNull) return default;
                int len;
                byte* at = cxrs_sheet_pixels(At, &len);
                return Native.Bytes((nint)at, len);
            }
        }

        /// <summary>Bytes it keeps.</summary>
        public long Bytes => cxrs_sheet_bytes(At);

        public void Free() => cxrs_sheet_free(At);
    }

    /// <summary>A running ripple. Null is none.</summary>
    internal readonly record struct Ripple(nint At)
    {
        public bool IsNull => At == 0;

        /// <summary>Of slot <paramref name="slot"/>'s picture; null for one that is no power of two each way.</summary>
        public static Ripple Of(ReadOnlySpan<byte> px, int w, int h, int channels, Words words, int slot, bool mip)
        {
            nint at;
            fixed (byte* p = px)
                if (cxrs_ripple_new(p, (nuint)px.Length, w, h, channels, &words, slot, mip ? 1 : 0, &at) == 0) throw new OutOfMemoryException();
            return new Ripple(at);
        }

        /// <summary>Bytes it keeps.</summary>
        public long Bytes => cxrs_ripple_bytes(At);

        public void Wave() => cxrs_ripple_wave(At);

        /// <summary>The level it shows now, until it is worked on again.</summary>
        public ReadOnlySpan<byte> Warp(out bool mip)
        {
            int len, m;
            byte* at = cxrs_ripple_warp(At, &len, &m);
            mip = m != 0;
            return Native.Bytes((nint)at, len);
        }

        public View Seen
        {
            get
            {
                View v;
                cxrs_ripple_view(At, &v);
                return v;
            }
        }

        /// <summary>For a check: sets its clock.</summary>
        public void Pose(int sub, float phase) => cxrs_ripple_pose(At, sub, phase);

        public void Free() => cxrs_ripple_free(At);
    }

    /// <summary>How many sheets and ripples there are, held by slots or on their way.</summary>
    internal static int Alive => cxrs_motion_alive();

    [DllImport("cxrs")] private static extern int cxrs_sheet_new(byte* px, nuint len, int w, int h, int channels, int fullW, int numX, int mip, nint* o);
    [DllImport("cxrs")] private static extern void cxrs_sheet_free(nint sheet);
    [DllImport("cxrs")] private static extern long cxrs_sheet_bytes(nint sheet);
    [DllImport("cxrs")] private static extern long cxrs_ripple_bytes(nint ripple);
    [DllImport("cxrs")] private static extern byte* cxrs_sheet_pixels(nint sheet, int* len);
    [DllImport("cxrs")] private static extern byte* cxrs_sheet_cell(nint sheet, int frame, int* len, int* mip);
    [DllImport("cxrs")] private static extern int cxrs_ripple_new(byte* px, nuint len, int w, int h, int channels, Words* words, int slot, int mip, nint* o);
    [DllImport("cxrs")] private static extern void cxrs_ripple_free(nint ripple);
    [DllImport("cxrs")] private static extern void cxrs_ripple_wave(nint ripple);
    [DllImport("cxrs")] private static extern byte* cxrs_ripple_warp(nint ripple, int* len, int* mip);
    [DllImport("cxrs")] private static extern void cxrs_ripple_view(nint ripple, View* o);
    [DllImport("cxrs")] private static extern void cxrs_ripple_pose(nint ripple, int sub, float phase);
    [DllImport("cxrs")] private static extern int cxrs_motion_alive();
}
