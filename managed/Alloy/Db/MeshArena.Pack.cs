using System;
using System.Numerics;

namespace CX.Alloy.Db;

/// <summary>The arena's two PACKED streams: a vertex's tangent frame and its vertex paint, one 32-bit word
/// each. Both are written by the interleave and read straight back by the lit vertex stage, so the packing is
/// the whole contract between <c>MeshDef</c> and the GLSL -- there is no intermediate float form.</summary>
public static unsafe partial class MeshArena
{
    /// <summary>What the paint word holds for a mesh with no <c>.mdl</c> <c>colors</c> stream: opaque black
    /// <c>(0, 0, 0, 1)</c>, matching OpenGL's disabled generic vertex attribute default when
    /// <c>VertexPrimitiveFlat::SetupArrays</c> clears VDO bit <c>0x80</c> (<c>vCustomColor</c>).</summary>
    internal const uint PaintDefault = 0xFF000000u;   // not-an-offset: RGBA8 (0, 0, 0, 1) disabled-attrib default

    /// <summary>One tangent frame as <c>GL_INT_2_10_10_10_REV</c>: the unit tangent's xyz in three
    /// signed-normalized 10-bit lanes and its handedness in the 2-bit lane (+1 as 1, -1 as 3, two's
    /// complement). <b>Zero is "this mesh has no frame"</b> -- a real frame always has a non-zero handedness
    /// lane -- which is the one bit the lit stage tests to keep its derivative fallback.</summary>
    internal static uint PackTangent(Vector4 t)
    {
        float len2 = t.X * t.X + t.Y * t.Y + t.Z * t.Z;
        if (!(len2 > 1e-16f)) return 0;
        float s = 1f / MathF.Sqrt(len2);
        return Lane(t.X * s) | (Lane(t.Y * s) << 10) | (Lane(t.Z * s) << 20)
             | ((t.W < 0f ? 3u : 1u) << 30);
    }

    /// <summary>What the GPU reads back out of <paramref name="packed"/>: the sign-extended lanes over 511,
    /// and the handedness as +1/-1 (0 for the zero word, which is no frame at all).</summary>
    internal static Vector4 UnpackTangent(uint packed)
    {
        if (packed == 0) return default;
        int w = (int)(packed >> 30) & 3;
        return new Vector4(Signed(packed) / 511f, Signed(packed >> 10) / 511f, Signed(packed >> 20) / 511f,
                           w == 0 ? 0f : w <= 1 ? 1f : -1f);
    }

    /// <summary>One signed-normalized 10-bit lane. GL reads it back as <c>c / 511</c>, so the code is the
    /// value scaled by 511 and rounded, kept in two's complement.</summary>
    private static uint Lane(float v) => (uint)(int)MathF.Round(Math.Clamp(v, -1f, 1f) * 511f) & 0x3FF;

    /// <summary>The low ten bits of <paramref name="lane"/> read as a two's-complement signed value.</summary>
    private static int Signed(uint lane)
    {
        int c = (int)(lane & 0x3FF);
        return c >= 512 ? c - 1024 : c;
    }

    /// <summary>The two packed words this range uploaded for vertex <paramref name="v"/>, read off the host
    /// MIRROR -- byte for byte what went to the GPU. The bring-up and self-check read; false = no such range
    /// or vertex.</summary>
    internal static bool StreamProbe(int range, int v, out uint tangent, out uint paint)
    {
        float* f = stackalloc float[MostFloats];
        int fmt = cxrs_arena_vertex(range, v, f);
        tangent = fmt < 0 ? 0 : BitConverter.SingleToUInt32Bits(f[TanWord((Fmt)fmt)]);
        paint = fmt < 0 ? 0 : BitConverter.SingleToUInt32Bits(f[PaintWord((Fmt)fmt)]);
        return fmt >= 0;
    }

    /// <summary>UV set <paramref name="set"/> (1..3) as this range uploaded it for vertex <paramref name="v"/>, off
    /// the host MIRROR; false = no such range or vertex, or a format that carries no UV sets.</summary>
    internal static bool UvSetProbe(int range, int v, int set, out Vector2 uv)
    {
        uv = default;
        float* f = stackalloc float[MostFloats];
        int fmt = cxrs_arena_vertex(range, v, f);
        if (fmt < 0 || !CarriesUvSets((Fmt)fmt) || set is < 1 or > 3) return false;
        f += UvSetWord((Fmt)fmt) + 2 * (set - 1);
        uv = new Vector2(f[0], f[1]);
        return true;
    }

    /// <summary>The interleaved vertex this range uploaded, for a bring-up dump: position, normal and the UV
    /// lane the lit stage samples, off the host MIRROR.</summary>
    internal static bool VertexProbe(int range, int v, out Vector3 pos, out Vector3 nrm, out Vector2 uv, out Vector2 chart)
    {
        pos = nrm = default; uv = chart = default;
        float* f = stackalloc float[MostFloats];
        if (cxrs_arena_vertex(range, v, f) < 0) return false;
        pos = new Vector3(f[0], f[1], f[2]); nrm = new Vector3(f[3], f[4], f[5]);
        uv = new Vector2(f[6], f[7]); chart = new Vector2(f[8], f[9]);
        return true;
    }

    /// <summary>Floats of a vertex in the longest format.</summary>
    private const int MostFloats = 23;
}
