using CX.Framework;

namespace CX.Alloy;

/// <summary>Morph-frame selection, ported out of the engine's <c>AnimateHierarchy</c> @0x499990 and
/// Verus-verified in <c>cx_core::alloy_sims_core::anim_morph_frames</c>, pinned by <c>AnimMathCheck</c>.</summary>
internal static class AnimHierarchy
{
    /// <summary>
    /// Which morph frame each of the two pools uses, and whether it lerps into the next one.
    /// <para>The frame index is SHARED and the position pool clamps it in place before the UV pool reads it.</para>
    /// </summary>
    internal static void Frames(ref int frame, int vf, int tf, out bool lerpPos, out bool lerpUv, out int uvFrame)
    {
        RustP17MorphFrameResult r = RustHost.P17AsAnimMorphFrames(frame, vf, tf);
        frame = r.PosFrame;
        lerpPos = r.LerpPos != 0;
        lerpUv = r.LerpUv != 0;
        uvFrame = r.UvFrame;
    }
}
