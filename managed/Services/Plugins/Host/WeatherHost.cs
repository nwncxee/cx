using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>sdk/services/cx_weather.h <c>CxWeatherState</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CxWeatherState
{
    public int Kind, Row;
    public float Density, Wet, Snow, Ice, SnowStrength, WindX, WindY;
    public int Flags;
}

/// <summary>sdk/services/cx_weather.h <c>CxWeatherSurfaceCtx</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CxWeatherSurfaceCtx
{
    public float Dt;
    public int Flags;
    public float Density, MeltPerSec, Snow;
}

/// <summary>sdk/services/cx_weather.h <c>CxWeatherEdgeCtx</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct CxWeatherEdgeCtx
{
    public int What;
}

/// <summary>sdk/services/cx_weather.h <c>CxWeatherService</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct CxWeatherTable
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<CxWeatherState*, void> State;
    public delegate* unmanaged[Cdecl]<int, int*, int> ScriptableInt;
    public delegate* unmanaged[Cdecl]<int, float*, int> ScriptableFloat;
}

/// <summary>The <c>cx.weather</c> service: the weather CX draws, read-only, the server's shader uniform slots, and the
/// two points the lying weather fires (<see cref="Surface"/> once a frame, <see cref="Edge"/> at an area edge).</summary>
internal sealed unsafe class WeatherHost : IPluginHostService
{
    public string Name => "cx.weather";
    public uint Version => 1;

    /// <summary>cx_weather.h flags and constants.</summary>
    internal const int KindNone = 0, KindRain = 1, KindSnow = 2;
    internal const int FlagOn = 0x1, FlagInterior = 0x2, FlagTilesetOwnSnow = 0x4;  // not-an-offset: plugin ABI flag bits
    internal const int SurfaceCleared = 0x1, SurfaceSnowing = 0x2, SurfaceRaining = 0x4, SurfaceSettled = 0x8;  // not-an-offset: plugin ABI flag bits
    internal const int EdgeCleared = 0, EdgeArrived = 1;

    private sealed class WeatherHostState
    {
        public int Surface = -1, Edge = -1;
        public CxWeatherTable* Table;
    }

    private static readonly WeatherHostState _s = new();

    /// <summary>The points' ids; -1 until the services are prepared, which <see cref="HookPoints.Hooked"/> reads as unhooked.</summary>
    internal static int Surface => _s.Surface;
    internal static int Edge => _s.Edge;

    public void Prepare(HookService hooks, ExtenderLog log)
    {
        _s.Surface = HookPoints.DeclareHost("cx.weather.surface");
        _s.Edge = HookPoints.DeclareHost("cx.weather.edge");
    }

    public void* Table(string pluginId)
    {
        if (_s.Table != null) return _s.Table;
        var t = (CxWeatherTable*)NativeMemory.AllocZeroed((nuint)sizeof(CxWeatherTable));
        t->Version = Version;
        t->Size = (uint)sizeof(CxWeatherTable);
        t->State = &HState;
        t->ScriptableInt = &HScriptableInt;
        t->ScriptableFloat = &HScriptableFloat;
        _s.Table = t;
        return t;
    }

    /// <summary>The state a plugin reads, as CX holds it now.</summary>
    internal static CxWeatherState Read()
    {
        Vector2 wind = AlloyRenderer.AreaWind();
        return new CxWeatherState
        {
            Kind = Weather.CurrentKind switch { Weather.Kind.Rain => KindRain, Weather.Kind.Snow => KindSnow, _ => KindNone },
            Row = Weather.Type,
            Density = Weather.Density,
            Wet = Weather.WetShown,
            Snow = Weather.SnowShown,
            Ice = WaterHost.Ice,   // whatever plugin freezes the water says how much (cx.water set_ice)
            SnowStrength = Weather.SnowStrength?.V ?? 0f,
            WindX = wind.X,
            WindY = wind.Y,
            Flags = (Weather.Drawn ? FlagOn : 0) | (FrameInputs.Interior ? FlagInterior : 0) | (Weather.TilesetSkipsSnow ? FlagTilesetOwnSnow : 0),
        };
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void HState(CxWeatherState* o)
    {
        if (o != null) *o = Read();
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HScriptableInt(int slot, int* o)
    {
        if (o == null || AlloyRenderer.ScriptableInt(slot) is not int v) return 0;
        *o = v;
        return 1;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int HScriptableFloat(int slot, float* o)
    {
        if (o == null || AlloyRenderer.ScriptableFloat(slot) is not float v) return 0;
        *o = v;
        return 1;
    }
}
