// sdk/services/cx_highlight.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

/// <summary>cx_highlight.h <c>CX_HIGHLIGHT_*</c> flags.</summary>
public static class CxHighlightFlags
{
    public const uint Lit = 0x1, Half = 0x2, World = 0x4, Transition = 0x8, Generic = 0x10;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxHighlightFrameCtx
{
    public int Triggers;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxHighlightTrigger
{
    public uint Flags;
    public int Points;
    public float R, G, B, A;
    public float Height;
    public float MinX, MinY, MinZ, MaxX, MaxY, MaxZ;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxHighlightService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<int> Count;
    public delegate* unmanaged[Cdecl]<int, CxHighlightTrigger*, int> Get;
    public delegate* unmanaged[Cdecl]<int, float*, int, int> Outline;
    public delegate* unmanaged[Cdecl]<int, float, float, float, float, float, int> Submit;
    public delegate* unmanaged[Cdecl]<float*, int, float, float, float, float, float, int> SubmitOutline;
    public delegate* unmanaged[Cdecl]<int> Staged;
}
