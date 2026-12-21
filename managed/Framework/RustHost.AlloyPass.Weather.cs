using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>What a precipitation cull begin answers, matching <c>cx_alloy::weather::WeatherBegin</c> (16 bytes; checked
/// against <c>cxrs_alloy_weather_abi_size</c> by <c>Weather</c>'s self-check).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWeatherBegin
{
    public byte Status, Need;
    private byte _p0, _p1;
    /// <summary>The records the draws read, the commands they draw indirect from, and the commands' readback copy.</summary>
    public uint Drops, Cmd, CmdRead;
}

/// <summary>What a precipitation cull record answers, matching <c>cx_alloy::weather::WeatherOut</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustAlloyWeatherOut
{
    public byte Status;
    private byte _p0, _p1, _p2;
    public int Bytes, Binds;
    /// <summary>Nonzero: the commands were copied back under this generation; hand them to
    /// <see cref="RustHost.cxrs_alloy_weather_sampled"/> once the list has run.</summary>
    public int Sample;
}

/// <summary>Bridge to the Rust precipitation cull (<c>rust/cx_alloy/src/weather</c>, exports in
/// <c>rust/cx_ffi/src/alloy/pass_weather.rs</c>). Game thread only.</summary>
public static unsafe partial class RustHost
{
    /// <summary><c>cx_alloy::PASS_WEATHER</c>.</summary>
    internal const byte PassWeather = 54;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_weather_begin(nint dev, byte lastTry, RustAlloyWeatherBegin* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern byte cxrs_alloy_weather_record(RustAlloyFogBindSet* fall, RustAlloyFogBindSet* drip, int count, int drips,
                                                          RustAlloyWeatherOut* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern float cxrs_alloy_weather_step(double now, double wrap, byte culls);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_weather_quiet();
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void cxrs_alloy_weather_sampled(int generation, uint* words);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern void cxrs_alloy_weather_kept(uint* output);
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    internal static extern nuint cxrs_alloy_weather_abi_size(byte which);
}
