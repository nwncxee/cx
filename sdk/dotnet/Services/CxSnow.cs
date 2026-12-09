// sdk/services/cx_snow.h for C# plugins.
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

[StructLayout(LayoutKind.Sequential)]
public struct CxSnowTri
{
    public float Ax, Ay, Az, Bx, By, Bz, Cx, Cy, Cz;
    public int Surface, CellX, CellY;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxSnowCell
{
    public int X, Y;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxSnowStrideCtx
{
    public uint Id;
    public int Open, Printable;
    public float X, Y, Now, Wide, Span, FocusX, FocusY, TexelsPerM;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxSnowService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<float, void> SetDepth;
    public delegate* unmanaged[Cdecl]<float, void> SetGrassBuried;
    public delegate* unmanaged[Cdecl]<int, delegate* unmanaged[Cdecl]<void*, float, float, float>, void*, int> Provide;
    public delegate* unmanaged[Cdecl]<float> Depth;
    public delegate* unmanaged[Cdecl]<float, float, float> DepthAt;
    public delegate* unmanaged[Cdecl]<long> GroundSerial;
    public delegate* unmanaged[Cdecl]<uint> GroundScene;
    public delegate* unmanaged[Cdecl]<float> GroundCell;
    public delegate* unmanaged[Cdecl]<CxSnowCell*, int, int> GroundCells;
    public delegate* unmanaged[Cdecl]<void*, delegate* unmanaged[Cdecl]<void*, CxSnowTri*, void>, int> WalkFaces;
    public delegate* unmanaged[Cdecl]<void*, delegate* unmanaged[Cdecl]<void*, CxSnowTri*, void>, int> TileTris;
    public delegate* unmanaged[Cdecl]<float*, void> Focus;
    public delegate* unmanaged[Cdecl]<int, int, float, float, float, float, int> TrackPress;
    public delegate* unmanaged[Cdecl]<float, float, float, float, float, float, void> TrackBounds;
}
