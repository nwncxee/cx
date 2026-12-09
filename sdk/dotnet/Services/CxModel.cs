// sdk/services/cx_model.h for C# plugins.
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.PluginSdk;

/// <summary>cx_model.h <c>CxMeshArray</c> and <c>CxNodeKind</c>.</summary>
public static class CxMesh
{
    public const int Positions = 0, Normals = 1, Tangents = 2, Uv0 = 3, Colors = 7, Indices = 8, Faces = 9;
    public const int NodeTriMesh = 5, NodeSkin = 6, NodeAnimMesh = 7;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxModelCtx
{
    public byte* Name, Resref;
    public int Nodes, Reserved;
    public void* Call;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxModelNode
{
    public int Kind, Parent, HasMesh, Render, WalkMesh, Vertices, Indices, Faces;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxModelFace
{
    public int V0, V1, V2;
    public int SmoothGroup, Surface;
    public int Adj0, Adj1, Adj2;
    public Vector3 PlaneNormal;
    public float PlaneDistance;
}

[StructLayout(LayoutKind.Sequential)]
public struct CxMeshBounds
{
    public Vector3 BMin, BMax, Average;
    public float Radius, SurfaceArea;
}

[StructLayout(LayoutKind.Sequential)]
public unsafe struct CxModelService
{
    public uint Version, Size;
    public delegate* unmanaged[Cdecl]<CxModelCtx*, int, CxModelNode*, int> Node;
    public delegate* unmanaged[Cdecl]<CxModelCtx*, int, byte*, int, int> NodeName;
    public delegate* unmanaged[Cdecl]<CxModelCtx*, int, int, int*, void*> MeshArray;
    public delegate* unmanaged[Cdecl]<CxModelCtx*, int, int, int, void*> MeshResize;
    public delegate* unmanaged[Cdecl]<CxModelCtx*, int, CxMeshBounds*, int> MeshBounds;
    public delegate* unmanaged[Cdecl]<CxModelCtx*, int, CxMeshBounds*, int> MeshSetBounds;
}
