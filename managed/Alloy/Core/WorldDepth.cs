using System.Collections.Generic;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The world's depth convention: every depth target the world programs draw into, and every matrix that
/// feeds them. Casters and the GUI keep GL's depth through the translator's remap and are not described here.</summary>
internal static partial class WorldDepth
{
    /// <summary>What a world depth target is cleared to: the far plane.</summary>
    internal const float Clear = 0f;

    /// <summary>The test a fragment nearer than the stored depth passes.</summary>
    internal const CompareOp Nearer = CompareOp.Greater;

    /// <summary>The test a fragment at or nearer than the stored depth passes.</summary>
    internal const CompareOp NearerOrEqual = CompareOp.GreaterEqual;

    /// <summary>The terms of the one decode from a world depth d to metres from the eye, <c>A / (d + B)</c>, from the planes:
    /// the folded projection's M43 and M33.</summary>
    internal static (float A, float B) Decode(float near, float far)
        => RustHost.P19TailsWorldDepthDecode(near, far);

    /// <summary>GL projection or view-projection <paramref name="gl"/> as the world programs draw with it: clip z
    /// becomes <c>(w - z) / 2</c>, so the near plane lands at depth 1 and the far at 0. Folded in double, before
    /// any vertex is multiplied, which is where reversed-Z's precision comes from.</summary>
    internal static Matrix4x4 Fold(in Matrix4x4 gl) => RustHost.P19TailsWorldDepthFold(in gl);

    /// <summary>The GL matrix <see cref="Fold"/> made <paramref name="folded"/> from, for CPU geometry that reads GL's
    /// clip planes (frusta).</summary>
    internal static Matrix4x4 Unfold(in Matrix4x4 folded) => RustHost.P19TailsWorldDepthUnfold(in folded);

    /// <summary>GL matrix <paramref name="gl"/> as a world program draws with it into a map that keeps GL's window
    /// depth (a shadow cascade): clip z becomes <c>(z + w) / 2</c>.</summary>
    internal static Matrix4x4 FoldGl(in Matrix4x4 gl) => RustHost.P19TailsWorldDepthFoldGl(in gl);

    /// <summary>The fraction of its distance a wash is drawn nearer the eye: 2^-16, so a sheet 1 cm under a surface
    /// stays behind it to 655 m at any pitch, while one lying on the surface wins by at least 128 float steps.</summary>
    internal const float EyePull = 1f / 65536f;

    /// <summary>What a pulled stage adds to its folded clip z so its depth is the point's at <see cref="EyePull"/> nearer
    /// the eye: M43 (1/s - 1), s = 1 - <see cref="EyePull"/>. Zero for an orthographic pass (no planes).</summary>
    internal static float Pull(float near, float far) => RustHost.P19TailsWorldDepthPull(near, far);

    /// <summary>A world program's two stages for Vulkan: its clip z comes off a folded matrix, so it passes through;
    /// <paramref name="pull"/> adds the batch's <see cref="Pull"/> to it, <paramref name="exact"/> is a server's stage's.</summary>
    internal static VkProgramText Translate(string vs, string fs, IReadOnlyDictionary<string, uint> units, bool pull = false, bool exact = false)
        => VkGlsl.Translate(vs, fs, units, glDepth: false, pull: pull, exact: exact);
}
