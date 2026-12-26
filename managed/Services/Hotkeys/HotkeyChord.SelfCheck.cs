using System.Collections.Generic;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Hotkeys;

/// <summary>A server hotkey on a mouse button wants the press the chord layer asks as key -button, asked of the
/// consumer itself, as the stub host resolves no symbol to register it. A key wants its exact chord, with either Alt.
/// Oracle: the armed code written here.</summary>
internal static class HotkeyChord
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "HotkeyChord.SelfCheck");
        HashSet<int> armed = HotkeyStore.Armed;
        bool on = Hotkeys.Enabled.V;
        try
        {
            Hotkeys.Enabled.Set(true);
            HotkeyStore.Armed = new HashSet<int>();
            bool before = !HotkeyInputService.Chord.WantsKey(-4);
            HotkeyStore.Armed = new HashSet<int> { HotkeyProtocol.MouseBase + 4 };
            bool thumb = HotkeyInputService.Chord.WantsKey(-4), key = !HotkeyInputService.Chord.WantsKey(4);
            check.Expect(before && thumb && key, $"an armed Mouse4 hotkey wants the press asked as -4 and not key 4: none before {before}, -4 {thumb}, 4 free {key}");

            const int KeypadEnter = 0x40000058;   // not-an-offset: SDLK_KP_ENTER
            static bool Wants(int code, int key, int sdlMods)
            {
                HotkeyStore.Armed = new HashSet<int> { code };
                return HotkeyInputService.Chord.WantsChord(key, sdlMods) == true;
            }
            check.Expect(Wants(HotkeyProtocol.ModCtrl | 'f', 'f', SdlKeymod.LCtrl), "an armed Ctrl+F wants F with Ctrl held");
            check.Expect(!Wants(HotkeyProtocol.ModCtrl | 'f', 'f', 0), "and leaves plain F alone");
            check.Expect(Wants(HotkeyProtocol.ModAlt | 'f', 'f', SdlKeymod.LAlt) && Wants(HotkeyProtocol.ModAlt | 'f', 'f', SdlKeymod.RAlt), "either Alt is Alt");
            check.Expect(Wants(HotkeyProtocol.ModAlt | 'f', 'f', SdlKeymod.LCtrl | SdlKeymod.RAlt), "AltGr as Windows reports it is Alt, not Ctrl+Alt");
            check.Expect(Wants('\r', KeypadEnter, 0), "the keypad's Enter is Enter");
            check.Expect(Wants(HotkeyProtocol.MouseBase + 4 | HotkeyProtocol.ModShift, -4, SdlKeymod.Shift), "an armed Shift+Mouse4 wants its press");
        }
        finally
        {
            HotkeyStore.Armed = armed;
            Hotkeys.Enabled.Set(on);
        }
        log.Info(check.Ok ? "HotkeyChord.SelfCheck: passed" : "HotkeyChord.SelfCheck: FAILED");
        return check.Ok;
    }
}
