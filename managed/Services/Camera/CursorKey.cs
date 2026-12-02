using CX.Engine;
using CX.Framework;

namespace CX.Services.Camera;

/// <summary>The SDL codes one camera mode's cursor key presses: both Alt keys for "Alt", else the one key or thumb
/// button (-4 / -5) its name gives; 0 for none.</summary>
internal struct CursorCodes
{
    internal int A, B;
}

/// <summary>The action camera's cursor key: delegates press/lift/toggle state transitions to
/// <c>cx_core::cursor_key</c> via <see cref="RustHost"/>.</summary>
internal sealed unsafe class CursorKeyState
{
    /// <summary>The codes per camera mode, indexed like <see cref="CameraModes.ByMode"/>.</summary>
    internal readonly CursorCodes[] Codes = new CursorCodes[CameraModes.ByMode.Length];
    private RustCursorKey _s;

    internal CursorKeyState() => RustHost.CursorKeyInit(ref _s);

    /// <summary>The bound keys down now, from their press to their key-up; 0 when none.</summary>
    internal CursorCodes Down => new() { A = _s.DownA, B = _s.DownB };
    /// <summary>The toggle's latch, with the mode's <c>alttoggle</c> on: a tap freed the cursor until the next tap.</summary>
    internal bool Free => _s.Free != 0;

    /// <summary>Reads each mode's <c>cursorkey</c> into <see cref="Codes"/>. Cold: a setting's edit.</summary>
    internal void KeysChanged()
    {
        for (int i = 0; i < Codes.Length; i++) Codes[i] = Parse(CameraModes.ByMode[i].CursorKey.V);
        Reset();
    }

    /// <summary>One event from WinMessageHandler, in camera mode <paramref name="mode"/>, with the action camera's gate
    /// open or not. True when the event is the cursor key's and the game never sees it.</summary>
    internal bool Feed(SdlEvent* ev, bool gateOpen, int mode)
    {
        bool modeValid = (uint)mode < (uint)Codes.Length;
        int boundA = modeValid ? Codes[mode].A : 0;
        int boundB = modeValid ? Codes[mode].B : 0;
        bool altToggle = modeValid && CameraModes.ByMode[mode].AltToggle.V;
        if (ev->Type == MouseLookService.SdlKeyDown)
            return RustHost.CursorKeyFeed(
                ref _s, 0, ev->Sym, ev->Repeat, gateOpen, modeValid, boundA, boundB, altToggle,
                KeyNames.IsModifier(ev->Sym));
        if (ev->Type == MouseLookService.SdlKeyUp)
            return RustHost.CursorKeyFeed(
                ref _s, 1, ev->Sym, 0, gateOpen, modeValid, boundA, boundB, altToggle,
                KeyNames.IsModifier(ev->Sym));
        if (ev->Button is not (4 or 5)) return false;
        int code = -ev->Button;
        if (ev->Type == MouseLookService.SdlMouseDown)
            return RustHost.CursorKeyFeed(
                ref _s, 2, code, 0, gateOpen, modeValid, boundA, boundB, altToggle,
                KeyNames.IsModifier(code));
        if (ev->Type == MouseLookService.SdlMouseUp)
            return RustHost.CursorKeyFeed(
                ref _s, 3, code, 0, gateOpen, modeValid, boundA, boundB, altToggle,
                KeyNames.IsModifier(code));
        return false;
    }

    /// <summary>"Alt" is either Alt key, as SDL names neither so; any other name is the one press <see cref="KeyNames"/> reads.</summary>
    private static CursorCodes Parse(string name)
        => RustHost.CursorKeyIsAltName(name)
            ? new CursorCodes { A = (int)MouseLookService.SdlkLAlt, B = (int)MouseLookService.SdlkRAlt }
            : new CursorCodes { A = KeyNames.Code(name) };

    internal bool Freed(int mode)
    {
        bool modeValid = (uint)mode < (uint)Codes.Length;
        bool altToggle = modeValid && CameraModes.ByMode[mode].AltToggle.V;
        return RustHost.CursorKeyFreed(in _s, modeValid, altToggle);
    }

    /// <summary>Forgets the keys down and the toggle's latch.</summary>
    internal void Reset() => RustHost.CursorKeyReset(ref _s);
}
