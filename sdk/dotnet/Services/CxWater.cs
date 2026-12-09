// sdk/services/cx_water.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

/// <summary>cx_water.h <c>CX_WATER_*</c> flag bits.</summary>
public static class CxWaterFlags
{
    public const int Active = 1, Rain = 2, Snow = 4, Settled = 8;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxWaterTick
{
    public float Dt;
    public int Flags;
    public float Density, Snow, MeltSec;
    public int Frame;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxWaterService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<CxWaterTick*, void> State;
    public delegate* unmanaged[Cdecl]<int, float, void> SetIce;
    public delegate* unmanaged[Cdecl]<float> Ice;
}
