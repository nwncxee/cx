using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Ui;

/// <summary>One vertex of a <see cref="VertexBatch"/> stream: position, texture coordinates, colour and alpha.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct ShadedVertex
{
    /// <summary>Position.</summary>
    public float X, Y;
    /// <summary>Texture coordinates.</summary>
    public float U, V;
    /// <summary>Colour.</summary>
    public float R, G, B;
    /// <summary>Alpha.</summary>
    public float A;
}

/// <summary>The six vertices of one quad in a <see cref="VertexBatch"/> stream.</summary>
[InlineArray(6)]
public struct QuadVerts
{
    private ShadedVertex _vertex;

    /// <summary>Build a two-triangle axis-aligned quad via <c>cx_core::ui_host_core::fill_quad_verts</c>.</summary>
    internal static QuadVerts Fill(
        float x0, float y0, float x1, float y1,
        float u0, float v0, float u1, float v1,
        float r, float g, float b, float a)
    {
        RustHost.UiHostQuadFill(x0, y0, x1, y1, u0, v0, u1, v1, r, g, b, a, out QuadVerts q);
        return q;
    }
}
