using System;
using System.Collections.Generic;
using System.Diagnostics;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>Bottom footer bar of the settings panel (registry mode only): keeps <see cref="KnobPanel.ResetText"/>
/// safely away from the top-right close button, requires a two-click confirmation, disables itself when the active
/// section is already at defaults, and surfaces a live count of restart-pending changes on the left.</summary>
public sealed partial class KnobPanel
{
    public const string ClearSearchText = "Clear search";
    private const string FooterSavedText = "Changes save automatically";
    private const string FooterSearchHint = "Press Esc to clear search";

    private static readonly object RestartTipKey = new();

    private bool _hoverReset;
    private long _resetConfirmAt;
    private int _restartPending;
    private string _restartLabel = "";
    private string _restartTip = "";

    internal bool HasFooter => Source == null;
    private float FooterH => HasFooter ? 2.6f * Em : 0f;

    /// <summary>True while the footer Reset button is armed and waiting for its second confirmation click.</summary>
    internal bool ResetConfirmArmed
        => RustHost.KpIsWindowActive(_resetConfirmAt != 0, Clock(), _resetConfirmAt, (long)(KnobButton.ConfirmSec * Stopwatch.Frequency));

    private void DisarmReset() => _resetConfirmAt = 0;

    private float FooterBtnW
    {
        get
        {
            if (Small == null) return 9f * Em;
            float w = SearchActive
                ? UiText.Measure(Small, ClearSearchText)
                : MathF.Max(UiText.Measure(Small, ResetText), UiText.Measure(Small, ConfirmText));
            return w + 1.6f * Em;
        }
    }

    /// <summary>The footer Reset (or Clear search) button rect, anchored at the bottom-right of the content column —
    /// far from the header close button.</summary>
    internal void ResetRect(out float x0, out float x1, out float y0, out float y1)
    {
        x1 = List.X + List.W - Pad;
        x0 = x1 - FooterBtnW;
        float mid = Y + H - FooterH * 0.5f;
        y0 = mid - 0.85f * Em;
        y1 = mid + 0.85f * Em;
    }

    private bool OverReset(float mx, float my)
    {
        if (!HasFooter) return false;
        if (!SearchActive && !_resettable) return false;
        ResetRect(out float x0, out float x1, out float y0, out float y1);
        return In(mx, my, x0, x1, y0, y1);
    }

    /// <summary>Whether the page's Reset puts this knob back.</summary>
    private static bool PageResets(Knob k) => k.Tier is Tier.User or Tier.Advanced && !k.WholeSetup;

    /// <summary>True when the page's Reset would change something. Per frame: allocates nothing.</summary>
    private bool ActiveSubDirty()
    {
        if (Sub < 0 || Sub >= _subs.Length) return false;
        SubMenu sub = _subs[Sub];
        for (int i = 0; i < sub.Slices.Length; i++)
        {
            Knob[] ks = sub.Slices[i].Knobs;
            for (int j = 0; j < ks.Length; j++)
                if (PageResets(ks[j]) && !ks[j].IsDefault) return true;
        }
        return false;
    }

    /// <summary>Reset only the User and Advanced knobs belonging to the active submenu's slices.</summary>
    private void ResetActiveSubmenu()
    {
        if (Sub < 0 || Sub >= _subs.Length) return;
        SubMenu sub = _subs[Sub];
        for (int i = 0; i < sub.Slices.Length; i++)
        {
            Knob[] ks = sub.Slices[i].Knobs;
            for (int j = 0; j < ks.Length; j++)
            {
                Knob k = ks[j];
                if (PageResets(k)) k.Reset();
            }
        }
    }

    /// <summary>Recompute the cached restart-pending summary string and tooltip. Cold: called on layout/edit only.</summary>
    internal void RefreshRestartSummary()
    {
        if (!HasFooter) { _restartPending = 0; _restartLabel = ""; _restartTip = ""; return; }
        int count = 0;
        List<string>? names = null;
        foreach (KnobGroup g in KnobGroup.All)
        {
            if (g.OwnSurface) continue;
            IReadOnlyList<Knob> ks = g.Knobs;
            for (int i = 0; i < ks.Count; i++)
            {
                Knob k = ks[i];
                if (RustHost.KpKnobNeedsRestart((byte)k.Effect, k.BootMoved, (byte)k.Tier))
                {
                    count++;
                    (names ??= new List<string>(4)).Add(k.Label);
                }
            }
        }
        _restartPending = count;
        _restartLabel = count == 0 ? "" : count == 1 ? "↻ 1 setting needs a restart" : $"↻ {count} settings need a restart";
        _restartTip = names == null ? "" : "Restart the game to apply: " + string.Join(", ", names);
    }

    /// <summary>Handle clicks inside the bottom footer bar. Returns true when consumed.</summary>
    private bool ClickFooter(float mx, float my, bool wasResetArmed)
    {
        if (!HasFooter || mx < List.X || my < Y + H - FooterH) return false;
        if (OverReset(mx, my))
        {
            if (SearchActive)
            {
                ClearSearch();
                return true;
            }
            if (!ActiveSubDirty()) return true;
            if (!wasResetArmed)
            {
                _resetConfirmAt = Clock();
                return true;
            }
            ResetActiveSubmenu();
            DisarmReset();
            RefreshRestartSummary();
            LayoutRows();
            return true;
        }
        return true;
    }

    /// <summary>Update footer hover state and restart summary tooltip.</summary>
    private bool HoverFooter(float mx, float my)
    {
        bool hr = OverReset(mx, my);
        bool changed = hr != _hoverReset;
        _hoverReset = hr;
        if (HasFooter && _restartPending > 0 && Small != null && mx >= List.X && my >= Y + H - FooterH)
        {
            float lx0 = List.X + Pad, lx1 = lx0 + UiText.Measure(Small, _restartLabel);
            if (mx >= lx0 && mx < lx1)
            {
                Tip.Hover(RestartTipKey, _restartTip, lx0, Y + H - FooterH, Y + H);
                return true;
            }
        }
        return changed;
    }

    /// <summary>Draw the bottom footer bar across the right content column. Zero-alloc.</summary>
    private void DrawFooter(VertexBatch b, Skin? skin, GlyphAtlas small)
    {
        if (!HasFooter) return;
        float fx = List.X, fy0 = Y + H - FooterH, fy1 = Y + H;
        Fill(b, fx, fy0, fx + List.W, fy0 + 1f, ColBorder);

        float rightClip = fx + List.W - Pad;
        if (SearchActive || _resettable)
        {
            ResetRect(out float rx0, out float rx1, out float ry0, out float ry1);
            rightClip = rx0 - 0.6f * Em;
            if (SearchActive)
            {
                bool press = _pressReset && _hoverReset;
                float po = UiChrome.PressOffset(press);
                if (!Art(skin, press ? NativeChrome.ButtonOn : _hoverReset ? NativeChrome.ButtonHot : NativeChrome.Button, rx0, ry0, rx1, ry1))
                {
                    Fill(b, rx0, ry0, rx1, ry1, press ? Input : _hoverReset ? NavOn : HeaderBg);
                    Outline(b, rx0, ry0, rx1, ry1, _hoverReset || press ? Accent2 : Frame2);
                    Bevel(b, rx0, ry0, rx1, ry1, raised: !press);
                }
                else if (press) Bevel(b, rx0, ry0, rx1, ry1, raised: false, 0.85f);
                float tw = UiText.Measure(small, ClearSearchText);
                UiText.Draw(b, small, ClearSearchText, (rx0 + rx1 - tw) * 0.5f + po, (ry0 + ry1 - small.LineHeight) * 0.5f + small.Ascent + po, _hoverReset || press ? Hi : Tx, rx1);
            }
            else
            {
                bool dirty = ActiveSubDirty();
                bool armed = dirty && ResetConfirmArmed;
                float a = dirty ? 1f : OffAlpha;
                bool hot = dirty && _hoverReset;
                bool press = dirty && _pressReset && _hoverReset;
                float po = UiChrome.PressOffset(press);
                if (!Art(skin, press ? NativeChrome.ButtonOn : hot ? NativeChrome.ButtonHot : NativeChrome.Button, rx0, ry0, rx1, ry1, a))
                {
                    Fill(b, rx0, ry0, rx1, ry1, press ? Input : armed ? StripBg : hot ? NavOn : HeaderBg, a);
                    Outline(b, rx0, ry0, rx1, ry1, armed ? Warn : hot || press ? Accent2 : Frame2, a);
                    Bevel(b, rx0, ry0, rx1, ry1, raised: !press, a);
                }
                else if (press) Bevel(b, rx0, ry0, rx1, ry1, raised: false, 0.85f * a);
                string label = armed ? ConfirmText : ResetText;
                float tw = UiText.Measure(small, label);
                ChromeCol tc = armed ? Warn : hot || press ? Hi : Tx2;
                UiText.Draw(b, small, label, (rx0 + rx1 - tw) * 0.5f + po, (ry0 + ry1 - small.LineHeight) * 0.5f + small.Ascent + po, tc, rx1, a);
            }
        }

        string leftText = _restartPending > 0 ? _restartLabel : SearchActive ? FooterSearchHint : FooterSavedText;
        ChromeCol leftCol = _restartPending > 0 ? Warn : Tx3;
        float ty = (fy0 + fy1 - small.LineHeight) * 0.5f + small.Ascent;
        UiText.Draw(b, small, leftText, fx + Pad, ty, leftCol, rightClip);
        // The hold-to-peek hint follows the saved note, only when it fits whole: a cut-off key name would mislead.
        if (PeekHint.Length > 0 && _restartPending == 0 && !SearchActive)
        {
            float hx = fx + Pad + UiText.Measure(small, leftText) + 1.2f * Em;
            if (hx + UiText.Measure(small, PeekHint) <= rightClip) UiText.Draw(b, small, PeekHint, hx, ty, Tx2, rightClip);
        }
    }
}
