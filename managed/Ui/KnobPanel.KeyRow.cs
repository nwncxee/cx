using CX.Framework;
using CX.Services.Interact;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>The press-to-bind key row: a press on its box waits for a key or a thumb button, Escape or a click
/// elsewhere keeps the old key, Backspace unbinds, and a key already in use waits on the player's confirm.</summary>
public sealed partial class KnobPanel
{
    /// <summary>The key row waiting for a key, null when none is. A knob, not a row: a re-layout keeps the wait.</summary>
    private Knob? _keyKnob;
    /// <summary>Verus-verified key capture state machine (phase, chord/keys-only flags, held modifier mask).</summary>
    private RustKpKeyCaptureState _keyState;

    /// <summary>True while any key row is waiting for input.</summary>
    public bool WaitingAny => _keyKnob != null && _keyState.Phase != KpKeyPhase.Idle;

    /// <summary>True while <paramref name="r"/> waits for a key.</summary>
    public bool Waiting(Row r) => _keyKnob != null && _keyState.Phase != KpKeyPhase.Idle && ReferenceEquals(r.K, _keyKnob);

    /// <summary>What a key row reads with no key bound, and what its box says while it waits.</summary>
    internal const string UnboundText = "Unbound", WaitText = "Press a key";

    /// <summary>The key row's box text: its key, or while it waits the key held behind a warning, else live held
    /// modifier chord prompt or <see cref="WaitText"/>.</summary>
    internal string KeyBoxText(Row r)
    {
        if (!Waiting(r)) return r.Value;
        if (_keyPending != null) return _keyPending;
        if (_keyState.HeldModMask != 0) return KeyNames.HeldModPrompt(_keyState.HeldModMask);
        return WaitText;
    }

    /// <summary>Reset key-capture fields silently (no relayout) on panel open/close.</summary>
    private void ResetKeyCapture()
    {
        _keyKnob = null;
        _keyPending = null;
        _keyWarning = null;
        _keyState = default;
    }

    /// <summary>A key while a key row waits: Escape keeps the old key, Backspace unbinds, a chord modifier
    /// (Shift/Ctrl/Alt) holds for a second key or mouse click (releasing it alone binds the bare modifier),
    /// and any other key binds immediately with any held modifiers.</summary>
    private void WaitingKey(uint sdlKey, int sdlMods = 0)
    {
        RustKpKeyCaptureStep step = RustHost.KpKeyCaptureOnKey(in _keyState, sdlKey, sdlMods);
        _keyState = step.Next;
        switch (step.Outcome)
        {
            case KpKeyOut.Cancelled:
                StopWaiting();
                return;
            case KpKeyOut.ConfirmPending:
                ConfirmKey();
                return;
            case KpKeyOut.Unbind:
                Choose("");
                return;
            case KpKeyOut.HoldMod:
                return;
            case KpKeyOut.BindChord:
            {
                string chord = KeyNames.FormatChord((int)sdlKey, step.EffMods);
                if (chord.Length > 0) Choose(chord);
                return;
            }
            case KpKeyOut.BindBare:
            {
                string name = KeyNames.Name((int)sdlKey);
                if (name.Length > 0) Choose(name);
                return;
            }
        }
    }

    /// <summary>Called per frame from <see cref="KnobPanelService"/> with live <c>SDL_GetModState()</c>: if the
    /// player tapped and released a bare modifier key (e.g. Left Shift) without pressing a second key or clicking a
    /// mouse button, commit that bare modifier key now.</summary>
    internal void PollHeldModifier(int liveSdlMods)
    {
        if (_keyKnob == null || _keyWarning != null) return;
        int bareKey = RustHost.KpKeyCapturePollHeldMod(ref _keyState, liveSdlMods);
        if (bareKey != 0)
        {
            string bare = KeyNames.Name(bareKey);
            if (bare.Length > 0) Choose(bare);
        }
    }

    /// <summary>The waiting row takes <paramref name="name"/>: at once, or behind a warning when it clashes.</summary>
    private void Choose(string name)
    {
        if (_keyKnob is not Knob<string> ks) return;
        string? clash = KeyClash(ks, name);
        byte act = RustHost.KpKeyCaptureOnChoose(ref _keyState, clash != null);
        if (act == KpChooseAct.Commit) { ks.Set(name); StopWaiting(); return; }
        if (act == KpChooseAct.Warn)
        {
            _keyPending = name; _keyWarning = clash;
            LayoutRows();
        }
    }

    /// <summary>Ends the wait and drops any warning; the row keeps the key it had.</summary>
    private void StopWaiting()
    {
        bool warned = _keyWarning != null;
        _keyState = RustHost.KpKeyCaptureStop(in _keyState).Next;
        _keyKnob = null; _keyPending = null; _keyWarning = null;
        if (warned) LayoutRows();
    }

    /// <summary>A press anywhere ends the wait; true when it only dismissed a warning, so the press goes no further.</summary>
    private bool KeyDismissed()
    {
        bool warned = RustHost.KpKeyCaptureDismissClick(ref _keyState) || _keyWarning != null;
        _keyKnob = null; _keyPending = null; _keyWarning = null;
        if (warned) LayoutRows();
        return warned;
    }

    /// <summary>The help lines of key row <paramref name="r"/> while it warns: the clash and the two keys that answer it.</summary>
    private void KeyRowHelp(Row r, float w)
    {
        if (_keyWarning == null || !Waiting(r) || Small == null) return;
        r.Help = Wrap(Small, _keyWarning + " Enter binds it anyway; Esc keeps " + (r.K!.Format() is { Length: > 0 } old ? old : UnboundText) + ".", w);
        r.Warned = true;
    }

    /// <summary>A key row's box: its key, or while it waits a prompt in an accent frame.</summary>
    private void DrawKeyBox(VertexBatch b, Skin? rowArt, GlyphAtlas body, Row r, float top, float cy, float em, float alpha)
    {
        BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
        bool waiting = Waiting(r);
        bool art = Art(rowArt, NativeChrome.Edit, bx0, by0, bx1, by1, alpha);
        if (!art) Fill(b, bx0, by0, bx1, by1, Input, alpha);
        if (!art || waiting) Outline(b, bx0, by0, bx1, by1, waiting ? _keyWarning != null ? Warn : Accent2 : Frame2, alpha);
        UiText.Draw(b, body, KeyBoxText(r), bx0 + 0.4f * em, cy - body.LineHeight * 0.5f + body.Ascent, waiting ? Hi : Tx, bx1 - 0.3f * em, alpha);
    }

    /// <summary>A press on a key row: its box starts the wait.</summary>
    private void KeyPress(Row r, float top, float mx, float my)
    {
        BoxRect(r, top, out float bx0, out float bx1, out float by0, out float by1);
        if (In(mx, my, bx0, bx1, by0, by1) && r.K != null)
        {
            _keyKnob = r.K;
            _keyState = RustHost.KpKeyCaptureBegin(r.K.AllowChords, r.K.KeysOnly);
        }
    }

    /// <summary>The key the waiting row holds behind its clash warning, and the warning; null when none is showing.</summary>
    private string? _keyPending, _keyWarning;

    /// <summary>The clash the waiting row warns about, null when none is showing.</summary>
    public string? KeyWarning => _keyWarning;

    /// <summary>A mouse button while a key row waits: -4 / -5 (thumb buttons, with or without modifiers), or
    /// -1 / -2 / -3 (left / middle / right click) when combined with Ctrl/Shift/Alt. True when the row took it.</summary>
    public bool KeyButton(int code, int sdlMods = 0)
    {
        if (_keyKnob == null) return false;
        RustKpKeyCaptureStep step = RustHost.KpKeyCaptureOnMouseButton(in _keyState, code, sdlMods);
        if (step.Outcome == KpKeyOut.Ignored) return false;
        _keyState = step.Next;
        string name = step.Outcome == KpKeyOut.BindChord
            ? KeyNames.FormatChord(code, step.EffMods)
            : KeyNames.Name(code);
        if (name.Length == 0) return false;
        Choose(name);
        return true;
    }

    /// <summary>The player confirms the clash warning: the row binds the key.</summary>
    public void ConfirmKey()
    {
        bool shouldCommit = RustHost.KpKeyCaptureConfirm(ref _keyState);
        if (shouldCommit && _keyKnob is Knob<string> ks && _keyPending != null) ks.Set(_keyPending);
        StopWaiting();
    }

    /// <summary>The player declines the clash warning: the row keeps the key it had.</summary>
    public void DeclineKey() => StopWaiting();

    /// <summary>The warning <paramref name="row"/> shows before binding <paramref name="name"/>: the CX key setting or
    /// the game's Key Mapping action that already uses it. Null when nothing does.</summary>
    internal static string? KeyClash(Knob row, string name)
    {
        KeyNames.ParseChord(name, out int code, out int reqMods);
        if (code == 0) return null;
        if (reqMods != 0)
        {
            foreach (KnobGroup g in KnobGroup.All)
            {
                foreach (Knob k in g.Knobs)
                {
                    if (k == row || (row.KeyPeers != null && k.KeyPeers == row.KeyPeers) || k is not Knob<string> s || k.Kind != KnobKind.Key)
                        continue;
                    KeyNames.ParseChord(s.V, out int oc, out int om);
                    if (oc == code && om == reqMods)
                        return name + " is already bound to " + k.Label + " in " + k.Group.Title + (k.Group.SwitchedOff ? " (off)." : ".");
                }
            }
            return null;
        }
        if (KnobGroup.KeyHolder(code, row, KeyNames.Code) is { } hk) return name + " is already bound to " + hk.Label + " in " + hk.Group.Title + (hk.Group.SwitchedOff ? " (off)." : ".");
        return InteractInput.GameKeyAction(code) is { } action ? name + " already does " + action + " in the game's Key Mapping." : null;
    }
}
