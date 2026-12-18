using CX.Framework;

namespace CX.Graphics.Rhi;

/// <summary>Regression tests, E10 and E11, which held before the restore waited for its size: a fresh device draws depth
/// of field and FSR from the first frame, and a real resize gets depth of field back within a second. Oracle: the
/// device's own answers, and its context state (<c>cxrs_vk_fx_state</c>).</summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>The size a drag lets go at.</summary>
    private const int DraggedW = 1200, DraggedH = 800;

    internal void ResizeHoldsTodaySelfCheck(Checker check)
    {
        Cx569E11(check);
        Cx569E10(check);
    }

    // Given depth of field and FSR are on
    // When the game starts and the window keeps its size
    // Then both draw from the first frame, as today
    private void Cx569E11(Checker check)
    {
        // read before anything here forgets a context: this is the device's first frame, so it must hold none yet
        bool known = TryFx(false, out FxState dof0) & TryFx(true, out FxState fsr0);
        check.Expect(known, "E11: the device did not answer for its DoF and FSR context state");
        check.Expect(known && !dof0.Held && !fsr0.Held, "E11: the device already holds a DoF or FSR context before its first frame");
        string? dof = DofReady(RestoredW, RestoredH), fsr = FsrReady(RestoredW / 2, RestoredH / 2, RestoredW, RestoredH);
        if (dof != null && Fx(false).Refused) check.Skip($"E11: depth of field does not run on this device ({dof})");
        else check.Expect(dof == null, $"E11: depth of field does not draw on the first frame ({dof})");
        if (fsr != null && Fx(true).Refused) check.Skip($"E11: FSR does not run on this device ({fsr})");
        else check.Expect(fsr == null, $"E11: FSR does not draw on the first frame ({fsr})");
    }

    // Given depth of field is on
    // When the player drags the window to a new size and lets go
    // Then depth of field draws again within a second, at the new size
    private void Cx569E10(Checker check)
    {
        ForgetUpscalers();
        if (DofReady(RestoredW, RestoredH) is string no) { check.Skip($"E10: depth of field does not run on this device ({no})"); return; }
        int frames = 0;
        FxState after;
        try
        {
            while (frames < HeldFrames && DofReady(DraggedW, DraggedH) != null) frames++;
            after = Fx(false);
        }
        finally { ForgetUpscalers(); }
        check.Expect(frames < HeldFrames, $"E10: depth of field did not draw again within {HeldFrames} frames of the drag");
        check.Expect(after.Held && after.W == DraggedW && after.H == DraggedH,
            $"E10: depth of field was not made ready at the dragged size (holds {after.W}x{after.H})");
    }
}
