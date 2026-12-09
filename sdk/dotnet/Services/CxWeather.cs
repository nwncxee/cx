// sdk/services/cx_weather.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

/// <summary>cx_weather.h constants.</summary>
public static class CxWeatherAbi
{
    public const int KindNone = 0, KindRain = 1, KindSnow = 2;
    public const int On = 0x1, Interior = 0x2, TilesetOwnSnow = 0x4;
    public const int SurfaceCleared = 0x1, SurfaceSnowing = 0x2, SurfaceRaining = 0x4, SurfaceSettled = 0x8;
    public const int EdgeCleared = 0, EdgeArrived = 1;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxWeatherState
{
    public int Kind, Row;
    public float Density, Wet, Snow, Ice, SnowStrength, WindX, WindY;
    public int Flags;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxWeatherSurfaceCtx
{
    public float Dt;
    public int Flags;
    public float Density, MeltPerSec, Snow;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxWeatherEdgeCtx
{
    public int What;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxWeatherService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<CxWeatherState*, void> State;
    public delegate* unmanaged[Cdecl]<int, int*, int> ScriptableInt;
    public delegate* unmanaged[Cdecl]<int, float*, int> ScriptableFloat;
}
