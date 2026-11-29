using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>The voice command menu's regressions: approved example QC14, which held before the menu was built (the chat
/// bar owns the keyboard while the player types), and a panel the engine deactivated while a category stays set.</summary>
internal static class VoiceMenuRegressions
{
    private const uint KeyV = 0x76;   // not-an-offset: SDL key code

    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VoiceMenuRegressions.SelfCheck");
        ChatLayout was = ChatService.UseLayout(new ChatLayout(Window(100f, 400f)));
        try
        {
            VoiceMenuKit.Run(check, "QC14", TypedVStaysInLine);
            VoiceMenuKit.Run(check, "deactivated", DeactivatedPanelCloses);
        }
        finally { ChatService.UseLayout(was); }
        log.Info(check.Ok ? "VoiceMenuRegressions.SelfCheck: passed" : "VoiceMenuRegressions.SelfCheck: FAILED");
    }

    // Given the player is typing a line in the chat bar
    // When they type v
    // Then a v appears in the line and no voice menu opens
    private static void TypedVStaysInLine(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        var typed = new List<uint>();
        var bar = new Window(0, 0, 10, 10) { WantsKeyboard = true, OnKey = (k, _) => { typed.Add(k); return true; } };
        bool taken = UiInputService.RouteKeyDown(KeyV, 0, false, new UiInputService.EscUnder(false, false, IntPtr.Zero));
        kit.Frames(atlas, 0, 400);
        check.Expect(taken && typed.Count == 1 && typed[0] == KeyV && VoiceMenu.Panel.Alpha == 0f && kit.HiddenPanels.Count == 0,
                     "QC14 the chat bar takes the v and no voice menu opens");
        bar.WantsKeyboard = false;
    }

    // Given the voice menu is open on a category
    // When the engine deactivates its panel without clearing the category (ProcessKey's no-category path, a screen change)
    // Then the menu fades out
    private static void DeactivatedPanelCloses(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        kit.DeactivatePanel();
        kit.Frames(atlas, 416, 800);
        check.Expect(VoiceMenu.Panel.Alpha == 0f, $"a deactivated panel closes the menu (alpha {VoiceMenu.Panel.Alpha})");
    }
}
