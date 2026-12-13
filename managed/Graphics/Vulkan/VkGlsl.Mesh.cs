using System.Collections.Generic;
using CX.Framework;

namespace CX.Graphics.Rhi;

internal static partial class VkGlsl
{
    /// <summary>A mesh program's three stages as Vulkan GLSL, by the rules a pair goes through: one loose block all three
    /// declare alike, the mesh stage's outputs located as a vertex stage's are and the fragment stage's inputs matched to
    /// them by name. The texts land in <see cref="VkProgramText.Ts"/>, <see cref="VkProgramText.Ms"/> and
    /// <see cref="VkProgramText.Fs"/>; clip z passes through, as a world program's does.</summary>
    internal static VkProgramText TranslateMesh(string ts, string ms, string fs, IReadOnlyDictionary<string, uint> samplerUnits)
    {
        RustP16GlslProgram p = RustHost.P16GlslMesh(ts, ms, fs, samplerUnits, ScalarBlocks);
        return ToProgramText(p, default);
    }
}
