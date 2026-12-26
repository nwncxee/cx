using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>Where a placement's ghost stands: <c>cx_ffi::services::place::PlaceView</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustPlaceView
{
    public float X, Y, Z;
    /// <summary>Degrees, counter-clockwise seen from above.</summary>
    public float Yaw;
    public float Scale;
    private uint _placed, _inRange;

    /// <summary>False until the ghost has a place.</summary>
    public readonly bool Placed => _placed != 0;
    public readonly bool InRange => _inRange != 0;
}

/// <summary>Placing a model on the ground: bridge to <c>cx_core::services::place</c>. A handle of 0 answers nothing.</summary>
public static unsafe partial class RustHost
{
    /// <summary>Room for the longest reason, model name and answer, in bytes.</summary>
    private const int PlaceTextCap = 160;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_place_open(byte* val, nuint len, byte* reason, nuint cap, nuint* reasonLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_place_free(nint h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_place_model(nint h, byte* dst, nuint cap, nuint* len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_place_follows(nint h, int x, int y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_place_ground(nint h, float x, float y, float z);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_place_player(nint h, float x, float y, float z);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_place_wheel(nint h, int notches, byte lift);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_place_view(nint h, RustPlaceView* dst);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_place_click(nint h, byte* dst, nuint cap);

    /// <summary>Reads the value of <c>place.open</c>: a handle for <see cref="PlaceFree"/>, or 0 with why it is refused.</summary>
    internal static nint PlaceOpen(string value, out string why)
    {
        byte[] v = Encoding.UTF8.GetBytes(value);
        Span<byte> reason = stackalloc byte[PlaceTextCap];
        nuint n = 0;
        nint h;
        fixed (byte* vp = v)
        fixed (byte* rp = reason)
            h = cxrs_place_open(vp, (nuint)v.Length, rp, (nuint)reason.Length, &n);
        why = h != 0 ? "" : Encoding.UTF8.GetString(reason[..(int)n]);
        return h;
    }

    internal static void PlaceFree(nint h) => cxrs_place_free(h);

    /// <summary>The <c>placeables.2da</c> row the ghost is, or -1 when the server named <paramref name="model"/>.</summary>
    internal static int PlaceModel(nint h, out string model)
    {
        Span<byte> name = stackalloc byte[PlaceTextCap];
        nuint n = 0;
        int row;
        fixed (byte* p = name) row = cxrs_place_model(h, p, (nuint)name.Length, &n);
        model = Encoding.UTF8.GetString(name[..(int)n]);
        return row;
    }

    /// <summary>Does the ghost follow the pointer, now at this pixel? Not while it holds the server's start.</summary>
    internal static bool PlaceFollows(nint h, int x, int y) => cxrs_place_follows(h, x, y) != 0;

    internal static void PlaceGround(nint h, Vector3 at) => cxrs_place_ground(h, at.X, at.Y, at.Z);

    internal static void PlacePlayer(nint h, Vector3 at) => cxrs_place_player(h, at.X, at.Y, at.Z);

    internal static void PlaceWheel(nint h, int notches, bool lift) => cxrs_place_wheel(h, notches, lift ? (byte)1 : (byte)0);

    internal static RustPlaceView PlaceRead(nint h)
    {
        RustPlaceView v = default;
        cxrs_place_view(h, &v);
        return v;
    }

    /// <summary>What a left click answers, <c>x;y;z;yaw</c>, or null when it does nothing.</summary>
    internal static string? PlaceClick(nint h)
    {
        Span<byte> dst = stackalloc byte[PlaceTextCap];
        int n;
        fixed (byte* p = dst) n = (int)cxrs_place_click(h, p, (nuint)dst.Length);
        return n == 0 ? null : Encoding.UTF8.GetString(dst[..n]);
    }
}
