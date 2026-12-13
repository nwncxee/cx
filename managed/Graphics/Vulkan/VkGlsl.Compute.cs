using System.Collections.Generic;
using CX.Framework;

namespace CX.Graphics.Rhi;

internal static partial class VkGlsl
{
    /// <summary>One COMPUTE stage as Vulkan GLSL, by the same rules a program's two stages go through: loose
    /// uniforms into the shared std140 block (<paramref name="pushTail"/>'s into the push block instead), bindless
    /// constructions into set 1's array, each unbound sampler the unit <paramref name="samplerUnits"/> names. The
    /// text lands in <see cref="VkProgramText.Cs"/>; a stage with no varyings has no locations to assign.</summary>
    internal static VkProgramText TranslateCompute(string cs, IReadOnlyDictionary<string, uint> samplerUnits,
                                                   VkPushTail pushTail = default)
    {
        RustP16GlslProgram p = RustHost.P16GlslCompute(
            cs, samplerUnits, PackTailArgs(pushTail), pushTail.Bytes, ScalarBlocks);
        return ToProgramText(p, pushTail);
    }
}
