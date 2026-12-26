using System;
using System.Collections.Generic;
using System.Globalization;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Hotkeys;

/// <summary>
/// Client-owned consent gate: a server ArmSet that ADDS keys raises a client-drawn CX UI modal in
/// <see cref="UiLayer.Popup"/> (above every server NUI window, vanilla panel, and CX window). Because the client
/// draws and owns it, a server can neither cover, forge, nor auto-confirm it -- only an explicit Yes click arms
/// the keys; No, close, or Esc deny.
/// </summary>
internal static class HotkeyConsent
{
    // Yes / No button label strrefs -- the exact pair HandleQuitClick passes to CPanelOkCancel::Activate.
    private const uint OkStrRef = 0x2052, CancelStrRef = 0x2053;  // not-an-offset: a TLK strref

    private sealed class ConsentState
    {
        public ExtenderLog? Log;
        public bool Ready;
        public HashSet<int>? Pending;
        public bool Probe;
        public readonly HotkeyConsentModal Modal = new();
        public readonly ThemedSkin Skin = new();
        public Window? Window;
        public VertexBatch? Batch;
    }

    private static readonly ConsentState _s = new();

    public static void Init(ExtenderLog log)
    {
        _s.Log = log;
        _s.Ready = true;
        _s.Window ??= NewWindow(_s.Modal, OnOutcome, DrawModal, IsVisible);
    }

    /// <summary>Build a registered <see cref="Window"/> hosting <paramref name="modal"/> in <see cref="UiLayer.Popup"/>
    /// so it renders and captures input above every server NUI window and vanilla GUI panel.</summary>
    internal static Window NewWindow(
        HotkeyConsentModal modal,
        Action<byte> onOutcome,
        Action draw,
        Func<bool> isVisible)
    {
        return new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.Popup,
            Focusable = false,
            CapturesPointer = true,
            AboveScreenFade = true,
            DrawContent = draw,
            HitTestOverride = (_, _) => isVisible() && modal.Open,
            OnMouseMotion = (x, y) => isVisible() && modal.OnMouseMotion(x, y),
            OnMouseButton = (down, button, x, y) =>
            {
                if (!isVisible() || !modal.OnMouseButton(down, button, x, y, out byte outcome)) return false;
                if (outcome != HotkeyConsentModal.OutcomeNone) onOutcome(outcome);
                return true;
            },
            OnMouseWheel = _ => isVisible() && modal.Open,
            OnKey = (sdlKey, _) =>
            {
                if (!isVisible() || !modal.OnKey(sdlKey, out byte outcome)) return false;
                if (outcome != HotkeyConsentModal.OutcomeNone) onOutcome(outcome);
                return true;
            },
            OnEscape = () =>
            {
                if (!isVisible() || !modal.OnEscape(out byte outcome)) return false;
                if (outcome != HotkeyConsentModal.OutcomeNone) onOutcome(outcome);
                return true;
            },
            OnFocusLost = modal.FocusLost,
        };
    }

    private static bool IsVisible() => !LoadScreen.PanelUp && !CX.Alloy.MovieService.OnScreen;

    /// <summary>Called on login and on the master's off edge; fail-closed -- any pending (unconfirmed) keys are
    /// dropped, never armed, and an open modal closes immediately.</summary>
    public static void Reset()
    {
        _s.Pending = null;
        _s.Probe = false;
        CloseWindow(_s.Modal, _s.Window);
    }

    /// <summary>The <c>/hotkeys consent</c> body: spawn the modal with a fake key set so the whole round trip runs
    /// without a server. The answer is only logged, never granted or revoked.</summary>
    public static string Probe()
    {
        var fake = new HashSet<int> { 'f' | HotkeyProtocol.ModCtrl, HotkeyProtocol.MouseBase + 3 };
        if (!Prompt(fake)) return "[consent] modal not shown -- see the log";
        _s.Probe = true;
        return "[consent] modal up: answer it, then read the log";
    }

    /// <summary>
    /// Ask the player to consent to arming <paramref name="additions"/>. Returns true only if the modal was shown.
    /// Every false path (not initialized, disabled, a prompt already open) means "not armed"; the caller must not
    /// arm on false.
    /// </summary>
    public static bool Prompt(HashSet<int> additions)
    {
        if (!_s.Ready || additions.Count == 0) return false;
        if (!Hotkeys.Enabled.V)
        {
            _s.Log?.Info("HotkeyConsent: hotkeys.enabled is off; no approval asked, proposal dropped");
            return false;
        }
        if (_s.Pending != null)
        {
            _s.Log?.Info("HotkeyConsent: a consent prompt is already open; dropping this proposal");
            return false;
        }

        _s.Pending = additions;
        _s.Modal.Show(FormatKeyList(additions), TlkLabel(OkStrRef, "Yes"), TlkLabel(CancelStrRef, "No"));
        CX.Services.Nui.NuiWindowKeys.Cancel();   // the answer to this comes before a key a window waits for
        OpenWindow(_s.Window);
        _s.Log?.Info($"HotkeyConsent: prompting to arm {additions.Count} key(s)");
        return true;
    }

    internal static void OpenWindow(Window? win)
    {
        if (win == null) return;
        win.SuppressChords = true;
        UiHost.RequestKeyboard(win, true);
        UiHost.BringToFront(win);
    }

    internal static void CloseWindow(HotkeyConsentModal modal, Window? win)
    {
        modal.Close();
        if (win == null) return;
        win.SuppressChords = false;
        if (win.WantsKeyboard) UiHost.RequestKeyboard(win, false);
    }

    private static void OnOutcome(byte outcome)
    {
        var answered = _s.Pending;
        _s.Pending = null;
        CloseWindow(_s.Modal, _s.Window);
        if (answered == null) return;

        bool allowed = outcome == HotkeyConsentModal.OutcomeAllow;
        if (_s.Probe)
        {
            _s.Probe = false;
            _s.Log?.Info($"HotkeyConsent: probe answered result={(allowed ? 1 : 0)} ({(allowed ? "OK" : "deny")}); nothing granted");
            return;
        }
        if (allowed)
        {
            string token = HotkeyStore.Grant(answered, _s.Log!);
            SendGrantToken(token);
        }
        else
        {
            Revoke(answered);
            _s.Log?.Info("HotkeyConsent: player declined; revoked on the server");
        }
    }

    private static void DrawModal()
    {
        if (!_s.Modal.Open) return;
        if (!Hotkeys.Enabled.V) { Reset(); return; }
        if (!TextRig.Ready || TextRig.Atlas is not { } body) return;

        int vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280;
        int vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720;
        Skin? skin = _s.Skin.Begin(_s.Log, "HotkeyConsent");
        VertexBatch b = _s.Batch ??= new VertexBatch(body.SolidU, body.SolidV);

        // Flush backdrop scrim BEFORE native skin chrome so the scrim sits behind the modal card.
        b.Reset(body.SolidU, body.SolidV);
        _s.Modal.DrawScrim(b, vw, vh);
        if (b.VertexCount > 0)
            TextRig.DrawBatch(b.AsSpan(), b.VertexCount);

        b.Reset(body.SolidU, body.SolidV);
        _s.Modal.Emit(b, skin, body, vw, vh, Metrics.Scale, TextRig.AtlasEpoch);
        skin?.Flush();
        if (b.VertexCount > 0)
            TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    private static string TlkLabel(uint strRef, string fallback)
    {
        string text = Native.TlkText(strRef);
        if (string.IsNullOrWhiteSpace(text) || text == strRef.ToString(CultureInfo.InvariantCulture))
            return fallback;
        return text;
    }

    /// <summary>Send a Revoke for <paramref name="keys"/> so the server drops the binding. Used by deny and by client-initiated unbind.</summary>
    public static void Revoke(IEnumerable<int> keys)
    {
        string csv = string.Join(",", keys);
        if (csv.Length == 0) return;
        ClientApi.SendAscii(HotkeyProtocol.RevokeMajor, HotkeyProtocol.RevokeMinor, csv);
    }

    private static void SendGrantToken(string tokenHex)
    {
        string csv = string.Join(",", HotkeyStore.Consented);
        ClientApi.SendAscii(HotkeyProtocol.GrantTokenMajor, HotkeyProtocol.GrantTokenMinor, $"{tokenHex};{csv}");
    }

    internal static string FormatKeyList(HashSet<int> keys)
    {
        var names = new List<string>(keys.Count);
        foreach (int code in keys) names.Add(KeyName(code));
        return string.Join(", ", names);
    }

    /// <summary>
    /// Human-readable label. SDLK codes go through KeyNames.Name; mouse codes (MouseBase + button)
    /// and modifier prefixes are ours. The consent prompt is a security surface -- it MUST read
    /// "Ctrl+F", not "key ?", so the player knows what they are allowing.
    /// </summary>
    internal static string KeyName(int code)
    {
        int mods = code & HotkeyProtocol.ModMask;
        if (mods != 0)
        {
            string prefix = "";
            if ((mods & HotkeyProtocol.ModCtrl) != 0) prefix += "Ctrl+";
            if ((mods & HotkeyProtocol.ModShift) != 0) prefix += "Shift+";
            if ((mods & HotkeyProtocol.ModAlt) != 0) prefix += "Alt+";
            return prefix + KeyName(code & ~HotkeyProtocol.ModMask);
        }
        // Bound the mouse range: button is a byte, but SDLK scancode keys (bit 30) are also >= MouseBase,
        // so an unbounded check would mislabel every F-key/arrow "Mouse".
        if (code >= HotkeyProtocol.MouseBase && code <= HotkeyProtocol.MouseBase + 0xFF)
        {
            int btn = code - HotkeyProtocol.MouseBase;   // SDL button index
            return btn switch
            {
                1 => "Mouse Left",
                2 => "Mouse Middle",
                3 => "Mouse Right",
                4 => "Mouse X1",
                5 => "Mouse X2",
                _ => $"Mouse {btn}",
            };
        }
        string s = KeyNames.Name(code);
        return s.Length > 0 ? s : $"key {code}";
    }
}
