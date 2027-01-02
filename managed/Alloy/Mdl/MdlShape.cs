using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Framework;

namespace CX.Alloy.Mdl;

/// <summary>What Rust reads of a mesh that a part is drawn with (<c>cx_core::alloy::db::cloths::Shape</c>): a cloth keeps clear of its faces. The
/// mesh has one, which does not move, and writes it anew whenever one of these is another.</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct MeshShape
{
    public FaceDef* Faces;
    public int FacesN;
    public Vector3* Places;
    public int PlacesN;
    private readonly int _pad;
    public Vector3 Lo, Hi;
    public int Drawn;
    /// <summary>A number that nothing else written here ever had or gets, so that Rust knows a mesh again and never takes one for another.</summary>
    public long Stamp;

    private sealed class MeshShapeState { public long Stamps; }
    private static readonly MeshShapeState _written = new();

    internal static Kept<MeshShape> Of(MeshDef m)
    {
        var made = Kept.New(1, out Span<MeshShape> room);
        room[0].Write(m);
        return made;
    }

    internal void Write(MeshDef m)
    {
        ReadOnlySpan<FaceDef> faces = m.Faces;      // (neither moves, and the mesh has them for as long as it has this)
        ReadOnlySpan<Vector3> places = m.Positions;
        Faces = (FaceDef*)Unsafe.AsPointer(ref MemoryMarshal.GetReference(faces));
        Places = (Vector3*)Unsafe.AsPointer(ref MemoryMarshal.GetReference(places));
        (FacesN, PlacesN) = (faces.Length, places.Length);
        (Lo, Hi, Drawn) = (m.BMin, m.BMax, m.Render ? 1 : 0);
        Stamp = Interlocked.Increment(ref _written.Stamps);
    }
}
