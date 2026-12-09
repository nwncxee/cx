// sdk/services/cx_texture.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxTextureService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<void*, int, int, int, byte*> Out;
    public delegate* unmanaged[Cdecl]<int, uint, ulong, int> ProvideMaps;
    public delegate* unmanaged[Cdecl]<void> Reload;
}

/// <summary>sdk/services/cx_texture.h constants.</summary>
public static class CxTex
{
    public const int Rgba8 = 0, Plt = 1;
    public const uint Wrap = 0x1, Cutout = 0x2, EnvMap = 0x4, Tga = 0x8;
    public const uint MapNormal = 0x1, MapHeight = 0x2, MapRough = 0x4;
}

/// <summary>sdk/services/cx_texture.h <c>CxTexOffer</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxTexOffer
{
    public byte* Resref;
    public int Kind, Width, Height;
    public uint Flags;
    public ulong Variant;
}

/// <summary>sdk/services/cx_texture.h <c>CxTexWork</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxTexWork
{
    public byte* Resref;
    public int Kind, Width, Height;
    public uint Flags, Maps;
    public byte* Src;
    public ulong Variant;
    public byte* Note, Why;
    public void* Host;
}
