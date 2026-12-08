using System;
using CX.Framework;
using static CX.Ui.PanelChrome;

namespace CX.Ui;

/// <summary>Alloy renderer visibility and gating in the settings panel: an always-visible Alloy toggle card docked at
/// the bottom of the category sidebar, an <c>ALLOY ONLY</c> divider above the Graphics category, pill badges on
/// cross-cutting Alloy-dependent knobs, and clickable strips when Alloy is off or pending a restart.</summary>
public sealed partial class KnobPanel
{
    public const string AlloyCategory = "Graphics";
    public const string AlloyDividerText = "ALLOY ONLY";
    public const string AlloyBadgeText = "Alloy";
    public const string AlloyPartialBadgeText = "Alloy 3D";
    private const string AlloyKey = "alloy.enabled";
    private const string AlloyDockTip = "Switch between the Alloy Vulkan renderer (modern lighting, shadows, grass, weather, post-processing) and the game's original OpenGL renderer. Takes effect on next restart.";
    private const string AlloyReqTip = "Requires the Alloy renderer. Inactive when running the stock OpenGL renderer.";
    private const string AlloyPartialTip = "Wall muffling and room reverb require the Alloy renderer. Headphones, speakers, and volume mix still work on stock OpenGL.";

    private static readonly object AlloyDockTipKey = new();

    /// <summary>Live Alloy renderer runtime state supplied by <c>CX.Alloy.Renderer</c>. Null off-device or before
    /// Alloy initializes, in which case <c>alloy.enabled</c>'s own Boot/V govern the status display.</summary>
    internal static Func<(bool Active, bool Incapable, string Reason)>? AlloyRuntime;

    /// <summary>Resolves the <c>alloy.enabled</c> knob; swappable in self-checks so Alloy UI states test without
    /// touching the live registry.</summary>
    internal static Func<Knob<bool>?> AlloyKnobSource = static () => KnobGroup.Find(AlloyKey) as Knob<bool>;

    private bool _hoverAlloy;

    internal enum AlloyUiState { Active, PendingOff, PendingOn, Off, Incapable }

    /// <summary>Index of the Alloy-only <see cref="AlloyCategory"/> entry in <see cref="Categories"/>, or -1.</summary>
    internal int AlloyCatIndex => Source != null ? -1 : Array.FindIndex(Categories, static c => string.Equals(c, AlloyCategory, StringComparison.OrdinalIgnoreCase));

    /// <summary>True when the category sidebar draws the <see cref="AlloyDividerText"/> separator above Graphics.</summary>
    internal bool HasAlloyDivider => Source == null && AlloyCatIndex > 0;

    private float CatDividerH => SmallLh + 1.1f * Em;

    /// <summary>True when the sidebar docks the always-visible Alloy toggle card below the categories.</summary>
    internal bool HasAlloyDock => Source == null && AlloyKnobSource() != null;

    private float AlloyDockH => HasAlloyDock ? 4.3f * Em : 0f;

    private float AlloyBadgeW => (Small != null ? UiText.Measure(Small, AlloyBadgeText) : 2.5f * Em) + 0.7f * Em;
    private float AlloyPartialBadgeW => (Small != null ? UiText.Measure(Small, AlloyPartialBadgeText) : 3.6f * Em) + 0.7f * Em;

    /// <summary>Content y of category entry <paramref name="i"/>, leaving room for the Alloy divider above Graphics.</summary>
    private float CatContentY(int i) => 0.4f * Em + i * NavH + (HasAlloyDivider && i >= AlloyCatIndex ? CatDividerH : 0f);

    /// <summary>Screen top of category entry <paramref name="i"/>.</summary>
    internal float CatTop(int i) => Cats.ToScreen(CatContentY(i));

    /// <summary>Hit-test a category index in <see cref="Cats"/>, skipping the Alloy divider gap.</summary>
    private int CatAt(float mx, float my)
    {
        if (!Cats.Contains(mx, my) || Cats.OverBar(mx, my)) return -1;
        float cy = Cats.ToContent(my);
        for (int i = 0; i < Categories.Length; i++)
        {
            float top = CatContentY(i);
            if (cy >= top && cy < top + NavH) return i;
        }
        return -1;
    }

    internal AlloyUiState GetAlloyUiState(out string reason)
    {
        Knob<bool>? k = AlloyKnobSource();
        (bool active, bool incapable, string r) = AlloyRuntime?.Invoke() ?? (k?.Boot ?? true, false, "");
        reason = r;
        if (incapable) return AlloyUiState.Incapable;
        if (k == null) return active ? AlloyUiState.Active : AlloyUiState.Off;
        if (k.V && k.Boot) return AlloyUiState.Active;
        if (!k.V && k.Boot) return AlloyUiState.PendingOff;
        if (k.V && !k.Boot) return AlloyUiState.PendingOn;
        return AlloyUiState.Off;
    }

    /// <summary>True when Alloy-only value rows should appear greyed and inert (the player turned Alloy off, or the
    /// machine cannot run Vulkan). Turning Alloy back on un-greys rows immediately so players can configure Graphics
    /// before restarting.</summary>
    internal bool AlloyDisabledForRows
    {
        get
        {
            Knob<bool>? k = AlloyKnobSource();
            if (k == null) return false;
            AlloyUiState st = GetAlloyUiState(out _);
            return st == AlloyUiState.Incapable || !k.V;
        }
    }

    /// <summary>Banner text shown at the top of a submenu holding Alloy-required knobs whenever Alloy is not active.</summary>
    internal string? AlloyBannerText(out bool clickable)
    {
        AlloyUiState st = GetAlloyUiState(out string reason);
        switch (st)
        {
            case AlloyUiState.PendingOff:
                clickable = true;
                return "Alloy renderer will turn off on next restart — click here to keep it enabled.";
            case AlloyUiState.Off:
                clickable = true;
                return "Alloy renderer is off (Stock OpenGL) — click here to enable Alloy (requires restart).";
            case AlloyUiState.PendingOn:
                clickable = false;
                return "Alloy renderer is enabled for your next launch — restart the game to activate these settings.";
            case AlloyUiState.Incapable:
                clickable = false;
                return reason.Length > 0
                    ? $"Alloy renderer is unavailable this session: {reason}."
                    : "Alloy renderer is unavailable this session (running Stock OpenGL).";
            default:
                clickable = false;
                return null;
        }
    }

    /// <summary>Outer rect of the docked Alloy renderer card at the bottom of the category column.</summary>
    internal void AlloyDockRect(out float x0, out float x1, out float y0, out float y1)
    {
        x0 = Cats.X;
        x1 = Cats.X + Cats.W;
        y0 = Cats.Y + Cats.H;
        y1 = Y + H;
    }

    /// <summary>Pill toggle rect inside the docked Alloy renderer card.</summary>
    internal void AlloyToggleRect(out float x0, out float x1, out float y0, out float y1)
    {
        AlloyDockRect(out float dx0, out float dx1, out float dy0, out _);
        float tw = 2.2f * Em, th = 1.15f * Em;
        float pad = 0.7f * Em;
        x1 = dx1 - pad - 1f;
        x0 = x1 - tw;
        float cy = dy0 + 1.35f * Em;
        y0 = cy - th * 0.5f;
        y1 = cy + th * 0.5f;
    }

    /// <summary>Handle a press on the sidebar Alloy dock card. Toggles <c>alloy.enabled</c> and re-lays out.</summary>
    private bool ClickAlloyDock(float mx, float my)
    {
        if (!HasAlloyDock) return false;
        AlloyDockRect(out float x0, out float x1, out float y0, out float y1);
        if (!In(mx, my, x0, x1, y0, y1)) return false;
        Knob<bool>? k = AlloyKnobSource();
        if (k == null) return true;
        if (GetAlloyUiState(out _) == AlloyUiState.Incapable)
        {
            int gcat = AlloyCatIndex;
            if (gcat >= 0) { ClearSearch(); Category = gcat; SelectSub(0); SubCol.Reset(); Relayout(); TriggerContentAnim(); }
            return true;
        }
        k.Set(!k.V);
        RefreshRestartSummary();
        LayoutRows();
        return true;
    }

    /// <summary>Update hover &amp; tooltip state for the sidebar Alloy dock card.</summary>
    private bool HoverAlloyDock(float mx, float my)
    {
        bool hot = false;
        if (HasAlloyDock)
        {
            AlloyDockRect(out float x0, out float x1, out float y0, out float y1);
            hot = In(mx, my, x0, x1, y0, y1);
            if (hot) Tip.Hover(AlloyDockTipKey, AlloyDockTip, x0 + 0.5f * Em, y0, y1);
        }
        bool changed = hot != _hoverAlloy;
        _hoverAlloy = hot;
        return changed || hot;
    }

    /// <summary>Draw the <see cref="AlloyDividerText"/> divider above the Graphics category in <see cref="Cats"/>. Zero-alloc.</summary>
    private void DrawAlloyCatDivider(VertexBatch b, GlyphAtlas small)
    {
        if (!HasAlloyDivider) return;
        float top = Cats.ToScreen(CatContentY(AlloyCatIndex) - CatDividerH);
        if (top + CatDividerH <= Cats.Y || top >= Cats.Y + Cats.H) return;
        float x0 = Cats.X + NavPadX, x1 = Cats.X + Cats.W - (Cats.Overflows ? Cats.Width : 0f) - 0.6f * Em;
        Fill(b, x0, top + 0.45f * Em, x1, top + 0.45f * Em + 1f, ColBorder);
        UiText.Draw(b, small, AlloyDividerText, x0, top + 0.75f * Em + small.Ascent, Tx3, x1);
    }

    /// <summary>Draw the status indicator dot beside the Graphics category label. Zero-alloc.</summary>
    private void DrawAlloyCatDot(VertexBatch b, float cx, float cy)
    {
        if (!HasAlloyDock) return;
        AlloyUiState st = GetAlloyUiState(out _);
        ChromeCol col = st switch
        {
            AlloyUiState.Active => Ok,
            AlloyUiState.PendingOff or AlloyUiState.PendingOn or AlloyUiState.Incapable => Warn,
            _ => Off,
        };
        Fill(b, cx - DotR, cy - DotR, cx + DotR, cy + DotR, col);
    }

    /// <summary>Draw the always-visible Alloy renderer card docked below the category column. Zero-alloc.</summary>
    private void DrawAlloyDock(VertexBatch b, Skin? skin, GlyphAtlas body, GlyphAtlas small)
    {
        if (!HasAlloyDock) return;
        AlloyDockRect(out float x0, out float x1, out float y0, out float y1);
        if (skin == null)
            Fill(b, x0 + 1f, y0 - 1f, x1 - 1f, y1 - 1f, CatBg);
        Fill(b, x1 - 1f, y0 - 1f, x1, y1 - 1f, ColBorder);
        Fill(b, x0 + 1f, y0 - 1f, x1 - 1f, y0, ColBorder);

        float pad = 0.55f * Em;
        float cx0 = x0 + pad, cx1 = x1 - pad - 1f, cy0 = y0 + 0.45f * Em, cy1 = y1 - 0.5f * Em;
        if (!Art(skin, _hoverAlloy ? NativeChrome.ButtonHot : NativeChrome.Frame, cx0, cy0, cx1, cy1))
        {
            Fill(b, cx0, cy0, cx1, cy1, _hoverAlloy ? NavOn : MasterBg);
            Outline(b, cx0, cy0, cx1, cy1, _hoverAlloy ? Accent2 : ColBorder);
        }

        AlloyUiState st = GetAlloyUiState(out _);
        AlloyToggleRect(out float tx0, out float tx1, out float ty0, out float ty1);
        float cy = (ty0 + ty1) * 0.5f;
        float labelX = cx0 + 0.5f * Em;
        UiText.Draw(b, body, "Alloy", labelX, cy - body.LineHeight * 0.5f + body.Ascent, Tx, tx0 - 0.3f * Em);

        float t = _alloyToggleT < 0f ? (AlloyKnobSource() is { V: true } ? 1f : 0f) : _alloyToggleT;
        float ta = st == AlloyUiState.Incapable ? OffAlpha : 1f;
        FillLerp(b, tx0, ty0, tx1, ty1, ToggleOff, Accent, t, ta);
        OutlineLerp(b, tx0, ty0, tx1, ty1, Frame, Accent2, t, ta);
        float kd = (ty1 - ty0) - 0.3f * Em;
        float kx = (tx0 + 0.15f * Em) + t * ((tx1 - 0.15f * Em - kd) - (tx0 + 0.15f * Em));
        FillLerp(b, kx, cy - kd * 0.5f, kx + kd, cy + kd * 0.5f, Grip, Hi, t, ta);

        string status = st switch
        {
            AlloyUiState.Active => "Vulkan active",
            AlloyUiState.PendingOff => "↻ Restart: off",
            AlloyUiState.PendingOn => "↻ Restart: on",
            AlloyUiState.Incapable => "Unavailable",
            _ => "Stock OpenGL",
        };
        ChromeCol scol = st switch
        {
            AlloyUiState.Active => Ok,
            AlloyUiState.PendingOff or AlloyUiState.PendingOn or AlloyUiState.Incapable => Warn,
            _ => Tx3,
        };
        float sy = cy + body.LineHeight * 0.5f + 0.15f * Em + small.Ascent;
        UiText.Draw(b, small, status, labelX, sy, scol, cx1 - 0.4f * Em);
    }

    /// <summary>Width of a row's Alloy badge (if shown on this row) including leading gap.</summary>
    private float AlloyRowBadgeSpan(Row r)
        => r.AlloyBadge == AlloyRequirement.Required ? 0.45f * Em + AlloyBadgeW
         : r.AlloyBadge == AlloyRequirement.Partial ? 0.45f * Em + AlloyPartialBadgeW
         : 0f;

    /// <summary>Draw a row's <c>Alloy</c> / <c>Alloy 3D</c> pill badge after the label/marker, advancing <paramref name="pen"/>.</summary>
    private void DrawAlloyBadge(VertexBatch b, GlyphAtlas small, Row r, float cy, float alpha, ref float pen)
    {
        if (r.AlloyBadge == AlloyRequirement.None) return;
        bool partial = r.AlloyBadge == AlloyRequirement.Partial;
        string text = partial ? AlloyPartialBadgeText : AlloyBadgeText;
        float bw = partial ? AlloyPartialBadgeW : AlloyBadgeW;
        float bx0 = pen + 0.45f * Em, bx1 = bx0 + bw;
        float by0 = cy - small.LineHeight * 0.5f, by1 = cy + small.LineHeight * 0.5f;
        bool off = AlloyDisabledForRows;
        ChromeCol tc = off ? Warn : Accent2;
        ChromeCol fc = off ? StripBorder : BadgeFrame;
        Fill(b, bx0, by0, bx1, by1, off ? StripBg : NavOn, alpha * 0.85f);
        Outline(b, bx0, by0, bx1, by1, fc, alpha);
        UiText.Draw(b, small, text, bx0 + 0.35f * Em, cy - small.LineHeight * 0.5f + small.Ascent, tc, bx1, alpha);
        pen = bx1;
    }

    /// <summary>True when hovering over a row's Alloy badge pill; triggers an explanatory tooltip.</summary>
    private bool HoverAlloyBadge(Row r, float top, float mx)
    {
        if (r.AlloyBadge == AlloyRequirement.None || Body == null || Small == null || r.Label.Length == 0) return false;
        float x0 = RowLeft(r) + UiText.Measure(Body, r.Label[0]);
        if (r.HasMark) x0 += 0.4f * Em + Tooltip.MarkerW(Small);
        x0 += 0.45f * Em;
        float x1 = x0 + (r.AlloyBadge == AlloyRequirement.Partial ? AlloyPartialBadgeW : AlloyBadgeW);
        if (mx < x0 || mx >= x1) return false;
        string tip = r.AlloyBadge == AlloyRequirement.Partial ? AlloyPartialTip : AlloyReqTip;
        Tip.Hover(r.K ?? (object)r, tip, x0, top, top + r.H);
        return true;
    }
}
