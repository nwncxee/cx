// sdk/services/cx_upscale.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

/// <summary>cx_upscale.h constants.</summary>
public static class CxUp
{
    public const int Refuse = -1;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxUpscaleImage
{
    public ulong Image, View;
    public int Format;
    public uint Width, Height;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxUpscaleRecord
{
    public uint Version, Size;
    public void* Cmd;
    public CxUpscaleImage Color, Depth, Motion, Output;
    public float JitterX, JitterY, MvScaleX, MvScaleY;
    public uint RenderW, RenderH, OutputW, OutputH;
    public float FrameMs, NearZ, FarZ, FovY;
    public uint Reset;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxUpscaleService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, byte*, byte*,
        delegate* unmanaged[Cdecl]<void*, int, int, int, int, byte*, int, int>,
        delegate* unmanaged[Cdecl]<void*, CxUpscaleRecord*, byte*, int, int>, void*, int> RegisterUpscaler;
    public delegate* unmanaged[Cdecl]<delegate* unmanaged[Cdecl]<void*, void>, void*, int> Retire;
}
