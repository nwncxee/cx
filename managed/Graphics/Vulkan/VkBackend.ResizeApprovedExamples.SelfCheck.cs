using CX.Framework;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

/// <summary>Depth of field and FSR through a window restore (approved-spec, E8, E9 and the settling frames): one context
/// at the size the window comes back to. Oracle: the restore's sizes written out here, from the reporter's log, scaled
/// down, and the device's own count of contexts made and the size the held one was made for
/// (<c>cxrs_vk_fx_state</c>); the ready lines go to the process log, past the device's tap.</summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>The sizes one restore passes through on its way back, one frame each.</summary>
    private static readonly (int W, int H)[] RestoreSteps =
    [
        (320, 180), (384, 216), (448, 252), (512, 288), (576, 324), (640, 360), (704, 396), (768, 432),
        (832, 468), (896, 504), (960, 540), (1024, 576), (1088, 612), (1152, 648), (1216, 684),
    ];

    /// <summary>The size the window comes back to and the size it had before it was minimised.</summary>
    private const int RestoredW = 1280, RestoredH = 720, BeforeW = 1600, BeforeH = 900;

    /// <summary>Frames the restored size is held for: a second at 30 frames a second.</summary>
    private const int HeldFrames = 30;

    /// <summary>The upscaler's (<paramref name="fsr"/>) or depth of field's context state, as the device keeps it:
    /// contexts made so far, whether one is held, whether it was refused for good, and the size it was made for (FSR
    /// render then display size; DoF its size and two zeros).</summary>
    private readonly record struct FxState(uint Made, bool Held, bool Refused, int W, int H, int DisplayW, int DisplayH);

    /// <summary>The state, or a default one when the device would not answer; a check whose pass a default state
    /// would satisfy asks <see cref="TryFx"/>.</summary>
    private FxState Fx(bool fsr) => TryFx(fsr, out FxState s) ? s : default;

    /// <summary>False when the device would not answer, so a check can fail on it instead of reading zeros.</summary>
    private bool TryFx(bool fsr, out FxState state)
    {
        uint made = 0;
        byte ctx = 0, refused = 0;
        int* size = stackalloc int[4];
        state = default;
        if (!OnThread("Fx") || !Ok(cxrs_vk_fx_state(_dev, B(fsr), &made, &ctx, &refused, size))) return false;
        state = new FxState(made, ctx != 0, refused != 0, size[0], size[1], size[2], size[3]);
        return true;
    }

    internal void ResizeApprovedExamplesSelfCheck(Checker check)
    {
        Cx569E8(check);
        Cx569E9(check);
    }

    // Given depth of field is on
    // When the player restores the minimised game window
    // Then cx.log shows depth of field made ready once, at the restored size, and depth of field stays on for the session
    private void Cx569E8(Checker check)
    {
        ForgetUpscalers();
        if (DofReady(BeforeW, BeforeH) is string no) { check.Skip($"E8: depth of field does not run on this device ({no})"); return; }
        int settling = 0;
        string? last = null;
        uint before = Fx(false).Made;
        FxState after;
        try
        {
            foreach ((int w, int h) in RestoreSteps) if (DofReady(w, h) != null) settling++;
            for (int f = 0; f < HeldFrames; f++) last = DofReady(RestoredW, RestoredH);
            after = Fx(false);
        }
        finally { ForgetUpscalers(); }
        uint ready = after.Made - before;
        check.Expect(ready == 1, $"E8: one restore made depth of field ready {ready} times, not once");
        check.Expect(after.Held && after.W == RestoredW && after.H == RestoredH,
            $"E8: depth of field was not made ready at the restored size (holds {after.W}x{after.H})");
        check.Expect(last == null && !after.Refused, $"E8: after the restore depth of field is off ({last})");
        check.Expect(settling == RestoreSteps.Length, $"settling: {RestoreSteps.Length - settling} of the restore's passing sizes drew with depth of field");
    }

    // Given FSR is the upscaler
    // When the player restores the minimised game window
    // Then cx.log shows FSR made ready once, at the restored size
    private void Cx569E9(Checker check)
    {
        ForgetUpscalers();
        if (FsrReady(BeforeW / 2, BeforeH / 2, BeforeW, BeforeH) is string no) { check.Skip($"E9: FSR does not run on this device ({no})"); return; }
        int settling = 0;
        string? last = null;
        uint before = Fx(true).Made;
        FxState after;
        try
        {
            foreach ((int w, int h) in RestoreSteps) if (FsrReady(w / 2, h / 2, w, h) != null) settling++;
            for (int f = 0; f < HeldFrames; f++) last = FsrReady(RestoredW / 2, RestoredH / 2, RestoredW, RestoredH);
            after = Fx(true);
        }
        finally { ForgetUpscalers(); }
        uint ready = after.Made - before;
        check.Expect(ready == 1, $"E9: one restore made FSR ready {ready} times, not once");
        check.Expect(after.Held && after.W == RestoredW / 2 && after.H == RestoredH / 2 && after.DisplayW == RestoredW && after.DisplayH == RestoredH,
            $"E9: FSR was not made ready at the restored size (holds up to {after.W}x{after.H} into {after.DisplayW}x{after.DisplayH})");
        check.Expect(last == null && !after.Refused, $"E9: after the restore FSR is off ({last})");
        check.Expect(settling == RestoreSteps.Length, $"settling: {RestoreSteps.Length - settling} of the restore's passing sizes drew with FSR");
    }

    /// <summary>No DoF or FSR context, as on a fresh device, so an example's first size is made at once rather than
    /// settling from a size a golden before it left. The counts and refusals stay, so the examples read the count
    /// before and after.</summary>
    private void ForgetUpscalers()
    {
        if (OnThread("ForgetUpscalers")) _ = Ok(cxrs_vk_fx_forget(_dev));
    }
}
