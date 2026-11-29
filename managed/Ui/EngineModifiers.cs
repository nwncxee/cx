using System;
using CX.Engine;
using CX.Framework;

namespace CX.Ui;

/// <summary>Keeps the engine's held Shift and Ctrl, and the stock quickbar's row, true to the keyboard. The engine sets
/// both from its own key events, and drops those while a text field has the keyboard, so CX writes them then.</summary>
internal static unsafe class EngineModifiers
{
    /// <summary>The modifiers the last key event carried (-1 before the first), and whether a slot changed under a text
    /// field since the stock bar last drew its row.</summary>
    internal sealed class KeyModsState { public int Mods = -1; public bool BarStale; }
    private static readonly KeyModsState _seen = new();

    /// <summary>True while a slot changed under a text field waits for the stock bar to draw it.</summary>
    public static bool BarStale => _seen.BarStale;

    /// <summary>A key event, before the engine queues it; &lt;paramref name="dropped"/&gt; when the engine will not handle it.</summary>
    public static void OnKey(ushort mod, bool dropped)
    {
        CExoInputInternal engine = Engine();
        if (engine.IsNull) { _seen.Mods = mod; return; }
        if (Key(_seen, ref engine.ShiftHeld, ref engine.CtrlHeld, mod, dropped)) RedrawBar();
    }

    /// <summary>A mouse button event, before the engine queues it.</summary>
    public static void OnButton(int sdlModsNow, bool keyboardMode)
    {
        CExoInputInternal engine = Engine();
        if (!engine.IsNull && Button(_seen, ref engine.ShiftHeld, ref engine.CtrlHeld, sdlModsNow, keyboardMode)) RedrawBar();
    }

    /// <summary>Any event: draws the bar's row once no text field has the keyboard.</summary>
    public static void OnIdle(bool keyboardMode)
    {
        if (Owe(_seen, false, keyboardMode)) RedrawBar();
    }

    /// <summary>The game window lost focus: any key-up while unfocused never reaches us, so forget the last key
    /// event's modifiers and let the next click read SDL's live modifier state.</summary>
    public static void OnFocusLost() => FocusLost(_seen);

    /// <summary>Forget the last seen key-event modifiers so <see cref="Current"/> falls back to SDL's live state.</summary>
    public static void FocusLost(KeyModsState s) => s.Mods = -1;

    /// <summary>One key event: notes its modifiers, and writes them only when the engine drops the event. Otherwise the
    /// engine sets them itself, in turn with the clicks it has queued. True when the bar draws its row now.</summary>
    public static bool Key(KeyModsState s, ref int shift, ref int ctrl, int mods, bool dropped)
    {
        s.Mods = mods;
        return Owe(s, dropped && Settle(ref shift, ref ctrl, mods), dropped);
    }

    /// <summary>One mouse button event: settles to the last key event's modifiers, or SDL's own state before any. True
    /// when the bar draws its row now.</summary>
    public static bool Button(KeyModsState s, ref int shift, ref int ctrl, int sdlModsNow, bool keyboardMode)
        => Owe(s, Settle(ref shift, ref ctrl, Current(s.Mods, sdlModsNow)), keyboardMode);

    /// <summary>Whether the bar draws its row now: a slot changed, now or under a text field, and no field has the
    /// keyboard. While one has it the bar keeps its row, as the stock one does.</summary>
    public static bool Owe(KeyModsState s, bool changed, bool keyboardMode)
    {
        s.BarStale |= changed;
        if (keyboardMode || !s.BarStale) return false;
        s.BarStale = false;
        return true;
    }

    /// <summary>The modifiers to settle to: the last key event's, or SDL's own state before there was one.</summary>
    public static int Current(int lastKeyMods, int sdlModsNow) => lastKeyMods >= 0 ? lastKeyMods : sdlModsNow;

    /// <summary>Set the held slots to what these SDL modifiers say, either side of the keyboard counting; true when a slot
    /// was wrong.</summary>
    public static bool Settle(ref int shift, ref int ctrl, int sdlMods)
    {
        int s = (sdlMods & SdlKeymod.Shift) != 0 ? 1 : 0, c = (sdlMods & SdlKeymod.Ctrl) != 0 ? 1 : 0;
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
        // Then the click is a Shift-click
        check.Expect(Current(-1, 0x0001) == 0x0001, $"before any key event the mods were {Current(-1, 0x0001)}, not SDL's 0x1");

        // Given the last key event let Shift go, and SDL's state already counts a Shift press still in the queue
        // When a click queued before that press arrives
        // Then the click is not a Shift-click
        check.Expect(Current(0x0000, 0x0001) == 0x0000, $"a click before a queued Shift press read {Current(0x0000, 0x0001)}, not 0");

        // Given Shift was held when chat opened, so the bar shows its Shift row
        // When Shift is let go in chat, chat closes, and the player presses quickbar key 1
        // Then the engine no longer holds Shift, and the bar shows its unshifted row before the key runs
        var s1 = new KeyModsState();
        shift = 1; ctrl = 0;
        bool drawnInChat = Key(s1, ref shift, ref ctrl, 0x0000, dropped: true);
        check.Expect(!drawnInChat && shift == 0 && Key(s1, ref shift, ref ctrl, 0x0000, dropped: false) && !s1.BarStale,
            $"quickbar key after chat: shift={shift}, bar drawn in chat={drawnInChat}, still owed={s1.BarStale}");

        // Given chat has the keyboard
        // When the player holds Shift to type a capital letter
        // Then the engine holds Shift, and the bar keeps its row until chat closes
        var s2 = new KeyModsState();
        shift = 0; ctrl = 0;
        check.Expect(!Key(s2, ref shift, ref ctrl, 0x0001, dropped: true) && shift == 1 && s2.BarStale,
            $"a capital in chat: shift={shift}, bar owed={s2.BarStale}");

        // Given no text field has the keyboard, and a click on a creature is queued ahead of a Shift press
        // When the Shift press arrives
        // Then the engine handles the press in turn, so the click talks
        var s3 = new KeyModsState();
        shift = 0; ctrl = 0;
        check.Expect(!Key(s3, ref shift, ref ctrl, 0x0001, dropped: false) && shift == 0 && s3.Mods == 0x0001,
            $"a Shift press outside chat wrote shift={shift} ahead of the engine");

        // Given Shift was let go in chat, and SDL still counts a Shift press queued behind the click
        // When chat closes and the player clicks a creature
        // Then the click is not a Shift-click, so the player talks
        var s4 = new KeyModsState();
        shift = 1; ctrl = 0;
        Key(s4, ref shift, ref ctrl, 0x0000, dropped: true);
        shift = 1;
        check.Expect(Button(s4, ref shift, ref ctrl, 0x0001, keyboardMode: false) && shift == 0,
            $"a click after chat read shift={shift}, bar owed={s4.BarStale}");

        // Given chat has the keyboard, and the engine holds Shift from before it opened
        // When the player clicks in chat with no key held
        // Then the engine no longer holds Shift, and the bar keeps its row until chat closes
        var s5 = new KeyModsState { Mods = 0x0000 };
        shift = 1; ctrl = 0;
        check.Expect(!Button(s5, ref shift, ref ctrl, 0x0000, keyboardMode: true) && shift == 0 && s5.BarStale,
            $"a click in chat: shift={shift}, bar owed={s5.BarStale}");

        // Given Shift was held when the game window lost focus (e.g. Shift+Alt+Tab), and released outside the game
        // When the player clicks back into the game with SDL reporting no modifiers held
        // Then the click uses SDL's live state and clears Shift instead of re-injecting the stale pre-blur Shift
        var s6 = new KeyModsState();
        shift = 1; ctrl = 0;
        Key(s6, ref shift, ref ctrl, 0x0001, dropped: false);
        FocusLost(s6);
        check.Expect(Button(s6, ref shift, ref ctrl, 0x0000, keyboardMode: false) && shift == 0 && ctrl == 0,
            $"a click after focus loss with Shift released outside left shift={shift} ctrl={ctrl}");

        log.Info(check.Ok ? "EngineModifiers.SelfCheck: passed" : "EngineModifiers.SelfCheck: FAILED");
    }

    /// <summary>The engine's held Shift and Ctrl for the key probe, or "none" before the engine's input exists.</summary>
    public static string Describe()
    {
        CExoInputInternal engine = Engine();
        return engine.IsNull ? "none" : $"shift={engine.ShiftHeld} ctrl={engine.CtrlHeld}";
    }

    private static CExoInputInternal Engine()
    {
        IntPtr input = UiInputService.ExoInput();
        return input == IntPtr.Zero ? default : new CExoInput(input).Internal;
    }

    private static void RedrawBar()
    {
        CClientExoAppInternal app = UiHostService.LiveInternal();
        if (!app.IsNull && EngineFn.UpdateQuickBarAppearance != null) app.UpdateQuickBarAppearance();
    }
}
