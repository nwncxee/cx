using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>Approved example QC14 of the voice command menu, kept as a regression: it held before the menu was
/// built, since the chat bar owns the keyboard while the player types. Oracle: the key the bar receives.</summary>
internal static class VoiceMenuRegressions
{
    private const uint KeyV = 0x76;   // not-an-offset: SDL key code

    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VoiceMenuRegressions.SelfCheck");
        ChatLayout was = ChatService.UseLayout(new ChatLayout(Window(100f, 400f)));
        try { VoiceMenuKit.Run(check, "QC14", TypedVStaysInLine); }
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
}
