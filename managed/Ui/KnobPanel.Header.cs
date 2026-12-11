using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>The header's controls: the close ×, the collapse button left of it -- the panel folds to its title bar
/// (still movable), so what a setting changed can be seen behind it; a modal panel has none -- and the header button.</summary>
public sealed partial class KnobPanel
{
    public const string CollapseGlyph = "▾", ExpandGlyph = "▸";

    /// <summary>Folded to the title bar; a fresh open unfolds.</summary>
    public bool Collapsed { get; private set; }

    /// <summary>The height drawn and hit: the title bar alone while collapsed.</summary>
    public float ShownH => RustHost.KpPanelShownH(Collapsed, HeaderH, H);

    /// <summary>Header width the collapse button takes, left of the ×.</summary>
    private float CollapseSpan => Modal ? 0f : CloseW;

    /// <summary>The × box as drawn, so it does not reach into the collapse box left of it.</summary>
    private bool OverClose(float mx, float my)
    {
        float x1 = X + W - Pad + 0.2f * Em;
        return RustHost.KpRectContains(mx, my, x1 - CloseW, x1, Y, Y + HeaderH);
    }

    /// <summary>The header button's box (right of the title, left of the ×).</summary>
    public void HeaderButtonRect(out float x0, out float x1, out float y0, out float y1)
    {
        x1 = X + W - Pad - CloseW - CollapseSpan - 0.6f * Em; x0 = x1 - HeaderBtnW;
        float mid = Y + HeaderH * 0.5f;
        y0 = mid - HeaderBtnH * 0.5f; y1 = mid + HeaderBtnH * 0.5f;
    }

    /// <summary>A labelled dropdown in the header, left of the header button; empty = none. A pick runs
    /// <see cref="HeaderChoicePicked"/> with its index after setting <see cref="HeaderChoice"/>.</summary>
    public string[] HeaderChoices = System.Array.Empty<string>();
    /// <summary>The word drawn left of the header dropdown's box.</summary>
    public string HeaderChoiceLabel = "";
    /// <summary>The header dropdown's shown entry.</summary>
    public int HeaderChoice;
    /// <summary>Runs after a pick in the header dropdown, with the picked index.</summary>
    public System.Action<int>? HeaderChoicePicked;
    /// <summary>The open list's tag while it is the header dropdown's, so a pick is told from a row's.</summary>
    private static readonly object HeaderChoiceTag = new();

    /// <summary>The header dropdown's box: as wide as its widest choice, left of the header button.</summary>
    public void HeaderChoiceRect(out float x0, out float x1, out float y0, out float y1)
    {
        HeaderButtonRect(out float bx0, out _, out y0, out y1);
        x1 = (HeaderAction.Length > 0 ? bx0 : X + W - Pad - CloseW - CollapseSpan) - 0.4f * Em;
        float widest = 0f;
        foreach (string c in HeaderChoices) widest = System.Math.Max(widest, Body != null ? UiText.Measure(Body, c) : 6f * Em);
        x0 = x1 - widest - 1.8f * Em;
    }

    private bool OverHeaderChoice(float mx, float my)
    {
        if (HeaderChoices.Length == 0) return false;
        HeaderChoiceRect(out float x0, out float x1, out float y0, out float y1);
        return In(mx, my, x0, x1, y0, y1);
    }

    /// <summary>Open the header dropdown under its box.</summary>
    private void OpenHeaderChoice()
    {
        HeaderChoiceRect(out float x0, out float x1, out float y0, out float y1);
        Drop.OpenAt(HeaderChoices, HeaderChoice, HeaderChoiceTag, x0, y0, y1, x1 - x0, CtlH, VpH);
    }

    /// <summary>Draw the header button; returns the x the title must clip at.</summary>
    private float DrawHeaderButton(VertexBatch b, GlyphAtlas body, Skin? skin, float hbase, float titleClip)
    {
        if (HeaderAction.Length == 0) return titleClip;
        HeaderButtonRect(out float hx0, out float hx1, out float hy0, out float hy1);
        bool hot = _hoverHeaderBtn, press = _pressHeaderBtn && hot;
        float po = UiChrome.PressOffset(press);
        if (!Art(skin, press ? NativeChrome.ButtonOn : hot ? NativeChrome.ButtonHot : NativeChrome.Button, hx0, hy0, hx1, hy1))
        {
            Fill(b, hx0, hy0, hx1, hy1, press ? Input : hot ? Selected : NavOn);
            Outline(b, hx0, hy0, hx1, hy1, hot || press ? Accent2 : Frame2);
            Bevel(b, hx0, hy0, hx1, hy1, raised: !press);
        }
        else if (press) Bevel(b, hx0, hy0, hx1, hy1, raised: false, 0.85f);
        UiText.Draw(b, body, HeaderAction, hx0 + 0.9f * Em + po, hbase + po, hot || press ? Hi : Tx, hx1 - 0.4f * Em);
        return hx0 - 0.6f * Em;
    }

    /// <summary>Draw the header dropdown and its label; returns the x the title must clip at.</summary>
    private float DrawHeaderChoice(VertexBatch b, GlyphAtlas body, float hbase, float titleClip)
    {
        if (HeaderChoices.Length == 0) return titleClip;
        HeaderChoiceRect(out float x0, out float x1, out float y0, out float y1);
        string cur = (uint)HeaderChoice < (uint)HeaderChoices.Length ? HeaderChoices[HeaderChoice] : "";
        Dropdown.DrawBox(b, body, x0, y0, x1, y1, hbase, cur, C(Input), Tx);
        Outline(b, x0, y0, x1, y1, Drop.Open && ReferenceEquals(Drop.Tag, HeaderChoiceTag) ? Accent2 : Frame2);
        float lx = x0 - 0.4f * Em - UiText.Measure(body, HeaderChoiceLabel);
        UiText.Draw(b, body, HeaderChoiceLabel, lx, hbase, Tx2, x0);
        return lx - 0.6f * Em;
    }

    private bool OverHeaderButton(float mx, float my)
    {
        if (HeaderAction.Length == 0) return false;
        HeaderButtonRect(out float x0, out float x1, out float y0, out float y1);
        return In(mx, my, x0, x1, y0, y1);
    }

    private bool OverCollapse(float mx, float my)
    {
        if (Modal) return false;
        float x1 = X + W - Pad + 0.2f * Em - CloseW;
        return RustHost.KpRectContains(mx, my, x1 - CloseW, x1, Y, Y + HeaderH);
    }

    /// <summary>Fold or unfold; unfolding pulls the panel back on screen if it was parked low.</summary>
    public void ToggleCollapse()
    {
        Collapsed = !Collapsed;
        _searchFocused = false;
        Drop.Close(); Tip.Cut(); _grab = null; _hoverRow = null; _hoverDot = null; _hoverDotTip = "";
        if (!Collapsed) { Y = Window.ClampAxis(Y, H, VpH); Place(); }
    }

    /// <summary>The collapse glyph left of the ×.</summary>
    private void DrawCollapse(VertexBatch b, GlyphAtlas body, float closeX0, float hbase)
    {
        if (Modal) return;
        string g = Collapsed ? ExpandGlyph : CollapseGlyph;
        bool hot = _hoverCollapse, press = _pressCollapse && hot;
        float po = UiChrome.PressOffset(press);
        if (hot || press) Fill(b, closeX0 - CloseW, Y + 2f, closeX0, Y + HeaderH - 2f, press ? Input : NavOn, 0.6f);
        UiText.Draw(b, body, g, closeX0 - CloseW + (CloseW - UiText.Measure(body, g)) * 0.5f + po, hbase + po, hot || press ? Hi : Grip, closeX0);
    }
}
