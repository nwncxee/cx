using System;
using CX.Engine;
using CX.Framework;

namespace CX.Ui;

/// <summary>Keeps the engine's held Shift and Ctrl true to the keyboard. The engine sets each from its key's down and up,
/// but drops both while a text field has the keyboard, so a modifier let go while typing stayed held: a click on a
/// creature walked instead of talking, and a quickbar key ran its Shift row.</summary>
internal static unsafe class EngineModifiers
{
    private const int KmodShift = 0x0003, KmodCtrl = 0x00C0;  // not-an-offset: SDL KMOD_SHIFT / KMOD_CTRL

    private static readonly IntPtr _exoInputGlobal = Native.Sym(SymbolMap.ExoInput);

    private sealed class KeyModsState { public int Mods = -1; }
    /// <summary>The modifiers the last key event carried, -1 before the first: the keyboard as of that event, which
    /// SDL_GetModState is not while later events still wait in the queue.</summary>
    private static readonly KeyModsState _seen = new();

    /// <summary>Note a key event's modifiers and settle the engine to them, before the engine reads the event.</summary>
    public static void OnKey(ushort mod)
    {
        _seen.Mods = mod;
        Sync(mod);
    }

    /// <summary>Settle the engine to the last key event's modifiers (SDL's own state before any key event) ahead of a
    /// press that may read them.</summary>
    public static void OnPress(int sdlModsNow) => Sync(Current(_seen.Mods, sdlModsNow));

    /// <summary>The modifiers to settle to: the last key event's, or SDL's own state before there was one.</summary>
    public static int Current(int lastKeyMods, int sdlModsNow) => lastKeyMods >= 0 ? lastKeyMods : sdlModsNow;

    /// <summary>Set the held slots to what these SDL modifiers say, either side of the keyboard counting; true when a slot
    /// was wrong.</summary>
    public static bool Settle(ref int shift, ref int ctrl, int sdlMods)
    {
        int s = (sdlMods & KmodShift) != 0 ? 1 : 0, c = (sdlMods & KmodCtrl) != 0 ? 1 : 0;
        bool stale = shift != s || ctrl != c;
        shift = s;
        ctrl = c;
        return stale;
    }

    /// <summary>Held Shift and Ctrl follow the keys whatever the engine missed. Oracle: hand-written SDL_Keymod values
    /// from SDL_keycode.h (LSHIFT 0x1, RSHIFT 0x2, LCTRL 0x40, RCTRL 0x80, LALT 0x100) and the slots they must leave.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "EngineModifiers.SelfCheck");

        // Given Shift went down before chat opened, so the engine holds Shift
        // When Shift is let go while chat has the keyboard, and the key-up carries no modifier
        // Then the engine no longer holds Shift
        int shift = 1, ctrl = 0;
        check.Expect(Settle(ref shift, ref ctrl, 0x0000) && shift == 0 && ctrl == 0, $"a Shift let go in chat left shift={shift} ctrl={ctrl}");

        // Given Ctrl went down before chat opened
        // When Ctrl is let go in chat
        // Then the engine no longer holds Ctrl
        shift = 0; ctrl = 1;
        check.Expect(Settle(ref shift, ref ctrl, 0x0000) && shift == 0 && ctrl == 0, $"a Ctrl let go in chat left shift={shift} ctrl={ctrl}");

        // Given Shift went down while chat had the keyboard, so the engine missed it
        // When the player clicks with right Shift still held
        // Then the engine holds Shift
        shift = 0; ctrl = 0;
        check.Expect(Settle(ref shift, ref ctrl, 0x0002) && shift == 1 && ctrl == 0, $"a right Shift held read shift={shift} ctrl={ctrl}");

        // Given right Ctrl and left Shift are held and the engine already holds both
        // When a key event carries them
        // Then nothing changes
        shift = 1; ctrl = 1;
        check.Expect(!Settle(ref shift, ref ctrl, 0x0081) && shift == 1 && ctrl == 1, $"held Shift and Ctrl read shift={shift} ctrl={ctrl}");

        // Given only Alt is held
        // When the player clicks
        // Then the engine holds neither Shift nor Ctrl
        shift = 1; ctrl = 1;
        check.Expect(Settle(ref shift, ref ctrl, 0x0100) && shift == 0 && ctrl == 0, $"Alt alone read shift={shift} ctrl={ctrl}");

        // Given no key event has arrived since the client started
        // When the player clicks with Shift held
        // Then SDL's own state decides
        check.Expect(Current(-1, 0x0001) == 0x0001, $"before any key event the mods were {Current(-1, 0x0001)}, not SDL's 0x1");

        // Given the last key event let Shift go, and SDL's state already counts a Shift press still in the queue
        // When a click queued before that press arrives
        // Then the last key event decides
        check.Expect(Current(0x0000, 0x0001) == 0x0000, $"a click before a queued Shift press read {Current(0x0000, 0x0001)}, not 0");

        log.Info(check.Ok ? "EngineModifiers.SelfCheck: passed" : "EngineModifiers.SelfCheck: FAILED");
    }

    /// <summary>The engine's held Shift and Ctrl for the key probe, or "none" before the engine's input exists.</summary>
    public static string Describe()
    {
        CExoInputInternal engine = Engine();
        return engine.IsNull ? "none" : $"shift={engine.ShiftHeld} ctrl={engine.CtrlHeld}";
    }

    private static void Sync(int sdlMods)
    {
        CExoInputInternal engine = Engine();
        if (!engine.IsNull) Settle(ref engine.ShiftHeld, ref engine.CtrlHeld, sdlMods);
    }

    private static CExoInputInternal Engine()
    {
        IntPtr input = _exoInputGlobal == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)_exoInputGlobal;
        return input == IntPtr.Zero ? default : new CExoInput(input).Internal;
    }
}
