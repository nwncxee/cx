using System;
using System.Text;
using CX.Framework;
using CX.Services.ActionQueue;
using CX.Services.CombatText;
using CX.Services.Effects;
using CX.Services.Map;
using CX.Services.Nameplate;

namespace CX.Ui;

/// <summary>What the game's own panels cover (approved-spec, E1, E3, E4, E5). Oracle: the order each example states,
/// written here by hand as which letter of the frame must come under which. Plates and chat bubbles share one
/// window, so E1 and E3 are one check here; only the real client tells a bubble from a plate.</summary>
internal static class WorldLayerApprovedExamples
{
    private static bool Under(string frame, char below, char above)
    {
        int b = frame.IndexOf(below, StringComparison.Ordinal), a = frame.IndexOf(above, StringComparison.Ordinal);
        return b >= 0 && a >= 0 && b < a;
    }

    /// <summary>A frame with the world-anchored windows (p plates, d damage numbers), the minimap (m, persistent HUD at the
    /// back of the normal stack, #814) and the two HUD panels (a action queue, f active effects), each drawing its letter,
    /// the game's quickbar and Examine as Q and E.</summary>
    private static string HudLetters()
    {
        var drawn = new StringBuilder();
        string f = "";
        UiHost.Alone(() =>
        {
            Window d = CombatTextService.NewWindow(), p = NameplateService.NewWindow();
            Window a = ActionQueueService.NewWindow(), e = EffectsService.NewWindow();
            _ = MapService.NewMinimapWindow(static () => true, drawContent: () => drawn.Append('m'));
            d.DrawContent = () => drawn.Append('d');
            p.DrawContent = () => drawn.Append('p');
            a.DrawContent = () => drawn.Append('a');
            e.DrawContent = () => drawn.Append('f');
            f = FrameLetters.Alloy(drawn, "QE", "OM");
        });
        return f;
    }

    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "WorldLayerApprovedExamples.SelfCheck");
        string f = GuiFrameSelfCheck.Letters();

        // Given the Examine window is open over a creature on screen
        // When that creature's nameplate shows
        // Then the Examine window covers the nameplate
        //
        // Given the Examine window is open over a creature on screen
        // When that creature speaks and its chat bubble shows
        // Then the Examine window covers the chat bubble
        check.Expect(Under(f, 'p', 'E'), $"E1, E3 the Examine window draws after the plates' and bubbles' window: {f}");

        // Given a creature stands behind the game's own quickbar on screen
        // When that creature's nameplate shows
        // Then the quickbar covers the nameplate
        check.Expect(Under(f, 'p', 'Q'), $"E4 the game's quickbar draws after the plates' window: {f}");

        // Given the Examine window is open over a creature on screen
        // When that creature takes damage and the damage number shows
        // Then the Examine window covers the damage number
        check.Expect(Under(f, 'd', 'E'), $"E5 the Examine window draws after the damage numbers' window: {f}");

        // Given a creature's nameplate and a damage number behind the CX action queue and active effects panels
        // When the frame draws
        // Then both panels cover the nameplate and the damage number, and NUI covers both panels
        string h = HudLetters();
        check.Expect(Under(h, 'p', 'a') && Under(h, 'd', 'a') && Under(h, 'p', 'f') && Under(h, 'd', 'f'),
            $"the HUD panels draw after the plates' and damage numbers' windows: {h}");
        check.Expect(Under(h, 'a', 'N') && Under(h, 'f', 'N'), $"NUI draws over the HUD panels by default: {h}");
        // Given the CX minimap where a HUD panel was dragged over it
        // When the frame draws
        // Then the panel covers the minimap, as every CX panel does (#814), and the minimap still covers the world windows
        check.Expect(Under(h, 'm', 'a') && Under(h, 'm', 'f') && Under(h, 'p', 'm') && Under(h, 'd', 'm'),
            $"the HUD panels draw over the minimap, the minimap over plates and damage numbers: {h}");

        if (check.Ok) log.Info("WorldLayerApprovedExamples.SelfCheck: passed");
    }
}
