using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;

namespace CX.Framework;

/// <summary>The module date as this client holds it; <c>cx_core::alloy::pass::env::snow_area::SnowDate</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSnowDate
{
    public int Year, Month, Day, Hour;
    /// <summary>How far into the hour, 0..1; 0 where that is not known.</summary>
    public float HourPart;
}

/// <summary>What one frame asks of the area's snow with; <c>snow_area::SnowAreaIn</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSnowAreaIn
{
    public ResRef Area, Tileset;
    public RustSnowDate Date;
    public float Dt;
    /// <summary>The player's own melt time, in seconds.</summary>
    public float MeltSec;
    /// <summary>The cover on the ground now, 0..1.</summary>
    public float Ground;
    public byte Snowing, Indoors;
    /// <summary>1 while the player has only just arrived: nothing eases, all is as it is meant to be.</summary>
    public byte Settle;
    public byte Pad;
}

/// <summary>The snow this frame; <c>snow_area::SnowAreaNow</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSnowAreaNow
{
    /// <summary>The cover the ground heads for, 0..1; 0 where nothing keeps snow on it.</summary>
    public float Cover;
    /// <summary>Seconds a full cover takes to melt.</summary>
    public float MeltSec;
    public uint SeedA, SeedB;
    public float Mix;
    public Vector2 Offset;
    public float Crust;
    public float WindA, WindB, Wind;
    public float Roads;
    /// <summary>1 while something keeps snow on the ground: it is snowing, or a server holds it there.</summary>
    public byte Lies;
    /// <summary>1 while a server holds this amount here, snowfall or not.</summary>
    public byte Told;
    /// <summary>1 when a server changed what it asks for since the last frame.</summary>
    public byte Changed;
    public byte Pad;
}

/// <summary>The snow in the area the player is in (<c>cx_host::services::alloy::snow_area</c>): the content's
/// <c>cx_snow.2da</c>, the server's <c>snow.*</c> lines, and the answer of each frame. Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary>The size of record <paramref name="which"/>: 0 <see cref="RustSnowAreaIn"/>, 1 <see cref="RustSnowAreaNow"/>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_snow_area_abi_size(uint which);

    /// <summary>The content's table, no bytes for none; how many rows it gave.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_snow_area_load(byte* ptr, nuint len);

    /// <summary>A server line. 0 when taken; otherwise the refusal's length in bytes, as much of it as fits in
    /// <paramref name="err"/>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_snow_area_line(byte* key, nuint keyLen, byte* val, nuint valLen, byte* err, nuint errCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_snow_area_release(byte* prefix, nuint prefixLen);

    /// <summary>How many server lines are held.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_snow_area_held();

    /// <summary>The snow this frame. Allocates nothing.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_snow_area_tick(RustSnowAreaIn* ask, RustSnowAreaNow* outNow);

    internal static int SnowAreaLoad(byte[] table)
    {
        fixed (byte* p = table) return (int)cxrs_snow_area_load(p, (nuint)table.Length);
    }

    /// <summary>One server line: null when taken, else the reason.</summary>
    internal static string? SnowAreaLine(string key, string value)
    {
        const int Cap = 256;
        byte[] k = System.Text.Encoding.UTF8.GetBytes(key), v = System.Text.Encoding.UTF8.GetBytes(value);
        byte* err = stackalloc byte[Cap];
        nuint n;
        fixed (byte* pk = k)
        fixed (byte* pv = v)
            n = cxrs_snow_area_line(pk, (nuint)k.Length, pv, (nuint)v.Length, err, Cap);
        return n == 0 ? null : System.Text.Encoding.UTF8.GetString(err, (int)System.Math.Min(n, Cap));
    }

    internal static void SnowAreaRelease(string prefix)
    {
        byte[] p = System.Text.Encoding.UTF8.GetBytes(prefix);
        fixed (byte* pp = p) cxrs_snow_area_release(pp, (nuint)p.Length);
    }
}
