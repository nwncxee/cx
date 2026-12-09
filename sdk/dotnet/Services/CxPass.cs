// sdk/services/cx_pass.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

/// <summary>cx_pass.h constants.</summary>
public static class CxPassAbi
{
    public const int Lit = 0x1;
    public const int R32F = 1, Rg32F = 2, Rgba32F = 3;
    public const string AfterDeferredLights = "after.deferred_lights";
    /// <summary>Version 2: the compute step's point.</summary>
    public const string FrameCompute = "frame.compute";
}

/// <summary>A compute step's storage image (v2).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxPassImage
{
    public int Width, Height, Format;
}

/// <summary>cx_pass.h <c>CxComputeDesc</c> (v2).</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxComputeDesc
{
    public uint Size;
    public byte* Name, Point, Cs;
    public CxPassImage* Images;
    public int ImageCount;
    public byte** Uniforms;
    public int UniformCount;
    public byte* Array;
    public int ArrayLen;
    public delegate* unmanaged[Cdecl]<void*, CxPassRec*, void> Record;
    public void* User;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxPassRec
{
    public int Pass, Lit, Width, Height;
    public float NearZ, FarZ;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxPassDesc
{
    public uint Size;
    public byte* Name, Point, Vs, Fs;
    public int Inputs;
    public byte* ImageSampler;
    public byte** Uniforms;
    public int UniformCount;
    public delegate* unmanaged[Cdecl]<void*, CxPassRec*, void> Record;
    public void* User;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxPassService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int, CxPassDesc*, int> Declare;
    public delegate* unmanaged[Cdecl]<int, int, int, int, void*, long, void> Image;
    public delegate* unmanaged[Cdecl]<CxPassRec*, int, float, float, float, float, void> Set;
    public delegate* unmanaged[Cdecl]<CxPassRec*, int, int> Draw;
    // version 2: the compute step
    public delegate* unmanaged[Cdecl]<int, CxComputeDesc*, int> Compute;
    public delegate* unmanaged[Cdecl]<int, int, void*, long, int> Upload;
    public delegate* unmanaged[Cdecl]<CxPassRec*, System.Numerics.Vector4*, int, int> SetArray;
    public delegate* unmanaged[Cdecl]<CxPassRec*, int, int, int> Bind;
    public delegate* unmanaged[Cdecl]<CxPassRec*, int, int, int, int> Dispatch;
    public delegate* unmanaged[Cdecl]<int, int, byte*, int> Publish;
    public delegate* unmanaged[Cdecl]<CxPassRec*, int, int> Show;
}
