using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>The CX sky engine's owner (<c>cx_host::services::alloy::sky_engine</c>): the server's and the player's
/// <c>sky.*</c> lines, the <c>sky.engine</c> switch, the build-failure latch, and the CxSky block packed from them.</summary>
public static unsafe partial class RustHost
{
    /// <summary>A server line. 0 when taken; otherwise the refusal's length in bytes, as much of it as fits in
    /// <paramref name="err"/>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_sky_apply(byte* key, nuint keyLen, byte* val, nuint valLen, double nowSec, byte* err, nuint errCap);

    /// <summary>The player's own line (<c>/sky key=value</c>); an empty value drops it. As <see cref="cxrs_sky_apply"/>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_sky_local(byte* key, nuint keyLen, byte* val, nuint valLen, double nowSec, byte* err, nuint errCap);

    /// <summary>The player's <c>/sky sun ...</c> forms: a JSON object of <c>sky.scene</c> fields merged into the local
    /// <c>sky.scene</c> line. As <see cref="cxrs_sky_apply"/>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_sky_local_scene(byte* val, nuint valLen, double nowSec, byte* err, nuint errCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_sky_local_clear();

    /// <summary>0 auto, 1 on, 2 off.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_sky_set_mode(byte mode);

    /// <summary>0 low, 1 normal, 2 high, 3 photo.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_sky_set_clouds(byte quality);

    /// <summary>1 latches the old sky in for the session, 0 lifts the latch (a new device).</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_sky_set_failed(byte failed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_sky_failed();

    /// <summary>1 when the engine draws the sky this frame. Hot: once per staged sky.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern byte cxrs_sky_engine_on();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_sky_release(byte* prefix, nuint prefixLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_sky_clear();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern uint cxrs_sky_block_floats();

    /// <summary>The whole CxSky block for monotonic second <paramref name="nowSec"/>; 0 (nothing written) when
    /// <paramref name="len"/> is short of <see cref="cxrs_sky_block_floats"/>. Allocates nothing.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_sky_pack(double nowSec, float* dst, nuint len);

    /// <summary>What the last drawn sky does to the world (<c>cx_core::alloy::sky::world</c>); zeros while the engine
    /// does not draw.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_sky_world(RustSkyWorld* outp);

    /// <summary>An area's fog -- start, end, amount -- closed in to a bank in which one sees <paramref name="see"/> metres.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_sky_close_fog(float see, float* fog);

    /// <summary>1, and the answer, when the server has asked with <c>sky.report</c> since the last call.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_sky_report(RustSkyReport* outp);

    /// <summary><c>/sky looks</c>: one <c>id: description</c> line per look. Its length in bytes, as much of it as fits
    /// written to <paramref name="buf"/>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_sky_looks(byte* buf, nuint cap);

    /// <summary>The looks from the game's <c>cx_skylooks.2da</c>: <paramref name="found"/> 1 parses the
    /// <paramref name="len"/> bytes at <paramref name="ptr"/> as the whole set (an unreadable file is empty bytes, so only
    /// <c>default</c> is left); 0 (no such resource) puts CX's own back. A drawn look is resolved again.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_sky_load_looks(byte* ptr, nuint len, byte found);

    /// <summary>Where the looks came from and what was refused: a summary line, then one line per refusal naming the
    /// file, the row and the column. Its length in bytes, as much of it as fits written to <paramref name="buf"/>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_sky_looks_report(byte* buf, nuint cap);

    /// <summary>The <c>/sky</c> status line's length in bytes, as much of it as fits written to <paramref name="buf"/>.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern nuint cxrs_sky_status(double nowSec, byte* buf, nuint cap);

    /// <summary>The storm system's frame with the sky: the area's weather in, a strike request, Hold, the chance and the
    /// look's lightning out (<c>cx_core::alloy::sky::lightning::storm_tick</c>).</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_sky_storm_tick(RustSkyStormIn* inp, RustSkyStormOut* outp);

    /// <summary>Where a strike goes in the drawn sky: near <paramref name="azimuth"/> (degrees clockwise from north)
    /// from the eye at (<paramref name="eyeXKm"/>, <paramref name="eyeYKm"/>), into cloud, or heat lightning when there
    /// is none.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_sky_strike_place(double nowSec, float eyeXKm, float eyeYKm, float azimuth, uint seed, byte bolt, RustSkyPlacement* outp);

    /// <summary>The storm's live strike this frame, which the engine lights its clouds with.</summary>
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_sky_strike_feed(RustSkyStrikeFeed* feed, double nowSec);
}

/// <summary>Mirror of <c>lightning::StormIn</c> (24 bytes): <c>Kind</c> 0 none, 1 rain, 2 snow; <c>Take</c> 1 when a
/// strike request can be taken now.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSkyStormIn
{
    public double Now;
    public float Density;
    public int Chance;
    public byte Kind, Take;
    public ushort Pad0;
    public uint Pad1;
}

/// <summary>Mirror of <c>lightning::StormOut</c> (56 bytes). <c>Request</c> 0 none, 1 any, 2 a bolt, 3 a sheet;
/// <c>ReqAzimuth</c> NaN for anywhere.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSkyStormOut
{
    public byte On, Request, ReqThunder, Hold;
    public int Chance;
    public float ReqPower, ReqAzimuth, Amount, Bolts, Thunder;
    public byte Palette, Pad0, Pad1, Pad2;
    public System.Numerics.Vector3 Peak, Tail;
}

/// <summary>Mirror of <c>lightning::Placement</c> (28 bytes): where in the drawn sky a strike goes, km.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSkyPlacement
{
    public byte Found;
    public float Azimuth, DistKm, BaseKm, TopKm, Cloud, Haze;
}

/// <summary>Mirror of <c>lightning::StrikeFeed</c> (40 bytes): <c>Kind</c> 0 a sheet, 1 a bolt, 2 heat lightning;
/// <c>Col</c> linear.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSkyStrikeFeed
{
    public float Power, Azimuth, DistKm, HeightKm;
    public byte Kind;
    public float SpreadKm;
    public System.Numerics.Vector3 Col;
    public float Seed;
}

/// <summary>Mirror of <c>sky::World</c> (16 bytes): light to add to the area's ambient, linear, and how far one sees in
/// the sky's bank of fog in metres (0: no bank).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSkyWorld
{
    public System.Numerics.Vector3 Light;
    public float See;
}

/// <summary>Mirror of <c>sky::Report</c> (16 bytes): the question's number, what the engine does (1 idle, 2 drawing, 3
/// switched off, 4 failed), the lines refused since the last report, and the digest of the lines held.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSkyReport
{
    public int Asked, State, Refused, Held;
}
