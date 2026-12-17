using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Hotkeys;

/// <summary>
/// Client-owned CX UI modal that asks the player to allow or deny server-proposed hotkeys.
/// Pure state transitions and layout geometry live in <c>cx_core::services::hotkey_consent</c>;
/// this class wraps text, caches the layout, and emits themed chrome and text into a <see cref="VertexBatch"/>.
/// </summary>
internal sealed class HotkeyConsentModal
{
    internal const byte BtnNone = 0, BtnYes = 1, BtnNo = 2, BtnClose = 3;
    internal const byte OutcomeNone = 0, OutcomeAllow = 1, OutcomeDeny = 2;

    private const uint SdlEscape = 0x1B;  // not-an-offset: SDLK_ESCAPE
    private const string TitleText = "Hotkey Permission";
    private const string IntroText = "This server wants permission to track these keys as hotkeys:";
    private const string QuestionText = "Allow?";

    private RustHost.RustConsentModalState _state;
    private RustHost.RustConsentLayout _layout;
    private bool _layoutValid;
    private bool _dirty = true;

    private string _keyText = "";
    private string _yesLabel = "Yes";
    private string _noLabel = "No";
    private readonly List<string> _introLines = new(4);
    private readonly List<string> _keyLines = new(8);
    private string _overflowLine = "";

    private float _cacheVpW, _cacheVpH, _cacheScale, _cacheLineH;
    private int _cacheEpoch = int.MinValue;

    internal bool Open => _state.Open != 0;
    internal RustHost.RustConsentLayout Layout => _layout;
    internal bool LayoutValid => _layoutValid;

    internal void Show(string keyList, string yesLabel, string noLabel)
    {
        _keyText = keyList;
        _yesLabel = string.IsNullOrWhiteSpace(yesLabel) ? "Yes" : yesLabel;
        _noLabel = string.IsNullOrWhiteSpace(noLabel) ? "No" : noLabel;
        _dirty = true;
        _layoutValid = false;
        RustHost.HotkeyConsentOpen(ref _state);

        if (TextRig.ViewportW > 0 && TextRig.ViewportH > 0 && TextRig.Atlas is { } face)
            EnsureLayout(face, TextRig.ViewportW, TextRig.ViewportH, Metrics.Scale, TextRig.AtlasEpoch);
    }

    internal void Close()
    {
        RustHost.HotkeyConsentClose(ref _state);
        _layoutValid = false;
        _dirty = true;
    }

    internal void FocusLost() => RustHost.HotkeyConsentFocusLost(ref _state);

    internal bool OnMouseMotion(int x, int y)
    {
        if (!Open) return false;
        byte hit = _layoutValid ? RustHost.HotkeyConsentHitButton(in _layout, x, y) : BtnNone;
        return RustHost.HotkeyConsentStepMotion(ref _state, hit);
    }

    internal bool OnMouseButton(bool down, int button, int x, int y, out byte outcome)
    {
        if (!Open) { outcome = OutcomeNone; return false; }
        byte hit = _layoutValid ? RustHost.HotkeyConsentHitButton(in _layout, x, y) : BtnNone;
        outcome = RustHost.HotkeyConsentStepButton(ref _state, down, button, hit);
        if (outcome != OutcomeNone) UiSound.PlayButton();
        return true;
    }

    internal bool OnKey(uint sdlKey, out byte outcome)
    {
        if (!Open) { outcome = OutcomeNone; return false; }
        outcome = RustHost.HotkeyConsentStepKey(ref _state, sdlKey);
        if (outcome != OutcomeNone) UiSound.PlayButton();
        return true;
    }

    internal bool OnEscape(out byte outcome) => OnKey(SdlEscape, out outcome);

    /// <summary>Draw the dimmed full-screen modal backdrop behind the card frame.</summary>
    internal void DrawScrim(VertexBatch b, float vpW, float vpH)
    {
        if (!Open || vpW <= 0f || vpH <= 0f) return;
        b.Rect(0f, 0f, vpW, vpH, 0f, 0f, 0f, 0.52f);
    }

    /// <summary>Emit the modal card, wrapped key list, and Yes/No buttons into <paramref name="b"/> and <paramref name="skin"/>.
    /// Zero allocations once layout and wrapped lines are warm for the current viewport and font epoch.</summary>
    internal void Emit(VertexBatch b, Skin? skin, GlyphAtlas body, float vpW, float vpH, float scale, int fontEpoch)
    {
        if (!Open || vpW <= 0f || vpH <= 0f) return;
        EnsureLayout(body, vpW, vpH, scale, fontEpoch);

        ref readonly RustHost.RustConsentLayout l = ref _layout;
        float lh = body.LineHeight > 0f ? body.LineHeight : 18f * MathF.Max(scale, 1f);
        float asc = body.LineHeight > 0f ? body.Ascent : lh * 0.8f;

        // Card frame, header, key well, and footer
        UiChrome.Frame(b, skin, l.Card.X0, l.Card.Y0, l.Card.X1, l.Card.Y1, 0.98f);
        UiChrome.Header(b, skin, l.Header.X0, l.Header.Y0, l.Header.X1, l.Header.Y1, 1f);
        UiChrome.Panel(b, skin, l.Well.X0, l.Well.Y0, l.Well.X1, l.Well.Y1, 1f, listGround: true);
        UiChrome.Footer(b, skin, l.Footer.X0, l.Footer.Y0, l.Footer.X1, l.Footer.Y1, 1f);

        // Header title and close button
        float titleBase = l.Header.Y0 + (l.Header.Y1 - l.Header.Y0 - lh) * 0.5f + asc;
        UiText.Draw(b, body, TitleText, l.Card.X0 + l.PadX, titleBase, Hi, l.CloseBtn.X0 - 8f);
        bool closeHot = _state.HoverBtn == BtnClose;
        UiChrome.Close(b, skin, body, l.CloseBtn.X0, l.CloseBtn.Y0, l.CloseBtn.X1, l.CloseBtn.Y1,
                       closeHot, 1f, closeHot && _state.PressBtn == BtnClose);

        // Intro lines
        float textLeft = l.Card.X0 + l.PadX;
        float textRight = l.Card.X1 - l.PadX;
        float y = l.IntroY;
        for (int i = 0; i < _introLines.Count; i++)
        {
            UiText.Draw(b, body, _introLines[i], textLeft, y + asc, Tx, textRight);
            y += l.IntroStep;
        }

        // Key list inside recessed well
        float keyLeft = l.Well.X0 + l.WellPadX;
        float keyRight = l.Well.X1 - l.WellPadX;
        int visible = (int)Math.Min((uint)_keyLines.Count, l.VisibleKeyLines);
        bool truncated = _keyLines.Count > visible && visible > 0;
        int normalLines = truncated ? visible - 1 : visible;
        float ky = l.KeyY;
        for (int i = 0; i < normalLines; i++)
        {
            UiText.Draw(b, body, _keyLines[i], keyLeft, ky + asc, Warn, keyRight);
            ky += l.KeyStep;
        }
        if (truncated)
            UiText.Draw(b, body, _overflowLine, keyLeft, ky + asc, Tx2, keyRight);

        // Question line
        UiText.Draw(b, body, QuestionText, textLeft, l.QuestionY + asc, Hi, textRight);

        // Yes / No buttons
        bool yesHot = _state.HoverBtn == BtnYes;
        bool yesPressed = yesHot && _state.PressBtn == BtnYes;
        DrawButton(b, skin, body, in l.YesBtn, _yesLabel, active: true, hot: yesHot, pressed: yesPressed, lh, asc);

        bool noHot = _state.HoverBtn == BtnNo;
        bool noPressed = noHot && _state.PressBtn == BtnNo;
        DrawButton(b, skin, body, in l.NoBtn, _noLabel, active: false, hot: noHot, pressed: noPressed, lh, asc);
    }

    private static void DrawButton(
        VertexBatch b, Skin? skin, GlyphAtlas font, in RustHost.RustConsentRect r,
        string label, bool active, bool hot, bool pressed, float lh, float asc)
    {
        UiChrome.Button(b, skin, r.X0, r.Y0, r.X1, r.Y1, active, hot, danger: false, alpha: 1f, pressed: pressed);
        float po = UiChrome.PressOffset(pressed);
        float tw = UiText.Measure(font, label);
        float bx = MathF.Round(r.X0 + (r.X1 - r.X0 - tw) * 0.5f) + po;
        float by = MathF.Round(r.Y0 + (r.Y1 - r.Y0 - lh) * 0.5f) + asc + po;
        UiText.Draw(b, font, label, bx, by, active || hot ? Hi : Tx, r.X1 - 4f);
    }

    internal void EnsureLayout(GlyphAtlas body, float vpW, float vpH, float scale, int fontEpoch)
    {
        float lh = body.LineHeight;
        if (!_dirty && _layoutValid && vpW == _cacheVpW && vpH == _cacheVpH
            && scale == _cacheScale && fontEpoch == _cacheEpoch && lh == _cacheLineH)
            return;

        _cacheVpW = vpW;
        _cacheVpH = vpH;
        _cacheScale = scale;
        _cacheEpoch = fontEpoch;
        _cacheLineH = lh;
        _dirty = false;

        RustHost.RustConsentTextWidths w = RustHost.HotkeyConsentTextWidths(vpW, scale, lh);
        WrapText(body, IntroText, w.BodyW, _introLines);
        WrapText(body, _keyText, w.KeyW, _keyLines);

        float yesW = UiText.Measure(body, _yesLabel);
        float noW = UiText.Measure(body, _noLabel);
        _layout = RustHost.HotkeyConsentLayout(
            vpW, vpH, scale, lh,
            (uint)_introLines.Count, (uint)_keyLines.Count,
            yesW, noW);
        _layoutValid = true;

        int hidden = _keyLines.Count - (int)_layout.VisibleKeyLines;
        _overflowLine = hidden > 0 ? $"...and {hidden + 1} more line(s)" : "";
    }

    internal static void WrapText(GlyphAtlas font, string text, float maxWidth, List<string> dst)
    {
        dst.Clear();
        if (string.IsNullOrEmpty(text)) return;
        if (maxWidth <= 0f || font.LineHeight <= 0f)
        {
            dst.Add(text);
            return;
        }
        int start = 0;
        int len = text.Length;
        while (start < len)
        {
            while (start < len && text[start] == ' ') start++;
            if (start >= len) break;
            int end = start;
            int lastBreak = -1;
            while (end < len)
            {
                if (text[end] == ' ') lastBreak = end;
                float w = UiText.Measure(font, text.Substring(start, end - start + 1));
                if (w > maxWidth && end > start)
                {
                    if (lastBreak > start) end = lastBreak;
                    break;
                }
                end++;
            }
            dst.Add(text.Substring(start, end - start).TrimEnd());
            start = end;
        }
    }
}
