using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The frame's uniform arena as <see cref="StageResources"/>' Vulkan passes take it: a block staged and
/// recorded at once, for a compute pass outside every render pass.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>One of a native stage's own passes: its block filled from the engine's state and the stage's frame
    /// <paramref name="native"/>, staged and recorded into <paramref name="cl"/> now, and its set over the engine's and the sky
    /// engine's blocks and the images it binds by slot, into <paramref name="set"/>'s arrays. False when the arena is full (said) or
    /// Rust refused the stage. Hot: allocates nothing.</summary>
    internal static bool VkStagePass(CommandList cl, VkDefStage st, int* viewport, in RustAlloyNativeTerms native, ReadOnlySpan<ImageBinding> sampled,
                                     ReadOnlySpan<ImageBinding> images, RustAlloyFogBindSet* set)
    {
        BufferId arena = default;
        int len = 0, eng = -1;
        if ((st.Reads.Ubo & 1u << (int)VkUboKind.Engine) != 0 && (eng = VkStageEngine(cl, out arena, out len)) < 0) return false;
        FeatureTerms(viewport[2], viewport[3], out RustAlloyFeatTerms feat);
        VkDispatchFrame(default, default, out RustAlloyDispatchFrame frame);
        Span<BufferBinding> ubo = stackalloc BufferBinding[2];
        int nu = 0;
        // the sky engine's block is one buffer for the frame, packed ahead of the passes
        ubo[nu++] = new BufferBinding(UboSlots.Sky, VkSkyBuf());
        if (eng >= 0) ubo[nu++] = new BufferBinding(UboSlots.Engine, arena, eng, len);
        if (!VkEffectDispatch(st, in native, false, in frame.Binds, default, sampled, images, set, out RustAlloyStaged at, &feat, ubo[..nu])) return false;
        if (st.Block.Length > 0) cl.UpdateBuffer(_vkc.Arena, at.Loose, _vkc.ArenaBytes.Slice(at.Loose, (st.Block.Length + 3) & ~3));
        return true;
    }

    /// <summary>This frame's <c>CxEngine</c> block, staged and recorded into <paramref name="cl"/> now when this is its
    /// first reader; -1 when the arena is full.</summary>
    internal static int VkStageEngine(CommandList cl, out BufferId arena, out int len)
    {
        VkColourState s = _vkc;
        arena = s.Arena;
        len = EngineBytes;
        bool fresh = s.EngineAt == -1;
        int at = VkEngine();
        if (at >= 0 && fresh) cl.UpdateBuffer(s.Arena, at, s.ArenaBytes.Slice(at, (len + 3) & ~3));
        return at;
    }

    /// <summary>This frame's <c>CxImpulses</c> uniform buffer (or zero stand-in before the colour pass opens).</summary>
    internal static BufferId VkImpulsesBuf() => !_vkc.Impulses.IsNull ? _vkc.Impulses : _vkc.ZeroUbo;

    /// <summary>This frame's <c>CxSky</c> uniform buffer (or the zero stand-in before the colour pass opens).</summary>
    internal static BufferId VkSkyBuf() => !_vkc.Sky.IsNull ? _vkc.Sky : _vkc.ZeroUbo;

    /// <summary>Main view inverse view-projection even in interiors without a sky dome.</summary>
    internal static System.Numerics.Matrix4x4 MainInvVp => _vkc.MainInvVp;

    /// <summary>Program <paramref name="p"/>'s attachment to native stages <paramref name="a"/> and <paramref name="b"/>:
    /// which of its declarations are their images. Cold: once per program.</summary>
    private static void VkStageAttach(VkProg p, int a, int b)
    {
        p.StageA = a;
        p.StageB = b;
        p.StageBinds = StageResources.VkBinds(p.Opaques, a, b, draw: true);
    }
}
