using CX.Framework;

namespace CX.Graphics.Rhi;

/// <summary>A size that goes back to the context's own before it has held: the count starts again, so a window
/// rocking between two sizes makes no new depth of field context. Oracle: the frame counts written out here, and the
/// device's count of contexts made (<c>cxrs_vk_fx_state</c>).</summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>Frames on the new size each time it is visited: fewer than the settle asks for, more than half of it.</summary>
    private const int WobbleFrames = 5;

    internal void ResizeWobbleSelfCheck(Checker check)
    {
        ForgetUpscalers();
        if (DofReady(RestoredW, RestoredH) is string no) { check.Skip($"wobble: depth of field does not run on this device ({no})"); return; }
        bool known = TryFx(false, out FxState before);
        FxState after;
        try
        {
            for (int f = 0; f < WobbleFrames; f++) DofReady(DraggedW, DraggedH);
            DofReady(RestoredW, RestoredH);
            for (int f = 0; f < WobbleFrames; f++) DofReady(DraggedW, DraggedH);
            known &= TryFx(false, out after);
        }
        finally { ForgetUpscalers(); }
        check.Expect(known, "wobble: the device did not answer for its count of depth of field contexts");
        uint ready = after.Made - before.Made;
        check.Expect(known && ready == 0, $"wobble: a size that came back to the context's own between two short visits made {ready} new context(s)");
    }
}
